import { faCircleCheck, faCircleXmark, faPen, faPlus, faUserMinus } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Checkbox, Code, Group, Popover, Select, Stack, Table, Text, UnstyledButton } from '@mantine/core';
import { useDebouncedValue } from '@mantine/hooks';
import { keepPreviousData, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useMemo, useState } from 'react';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import getPermissions from '@/api/getPermissions.ts';
import Button from '@/elements/buttons/Button.tsx';
import Captcha, { useCaptcha } from '@/elements/captcha/Captcha.tsx';
import AccountContentContainer from '@/elements/containers/AccountContentContainer.tsx';
import Avatar from '@/elements/data-display/Avatar.tsx';
import Badge from '@/elements/data-display/Badge.tsx';
import Alert from '@/elements/feedback/Alert.tsx';
import Spinner from '@/elements/feedback/Spinner.tsx';
import ConfirmationModal from '@/elements/modals/ConfirmationModal.tsx';
import PermissionSelector from '@/elements/PermissionSelector.tsx';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useGlobalStore } from '@/stores/global.ts';
import './app.css';

const API = '/api/client/extensions/dev.tylerbravin.bulkshare';
const MAX_BATCH = 25;

interface Person {
  uuid: string;
  username: string;
  email: string;
  avatar: string | null;
}

interface ServerEntry {
  uuid: string;
  uuid_short: string;
  name: string;
  owner: string;
  egg: string;
  can_add: boolean;
  can_update: boolean;
  can_remove: boolean;
  unavailable: string | null;
  target_owns: boolean;
  target_permissions: string[] | null;
}

interface Outcome {
  server: string;
  ok: boolean;
  error: string | null;
}

const plural = (n: number) => `${n} server${n === 1 ? '' : 's'}`;

/** What can be done on a server for the chosen person, and why not. */
function statusOf(server: ServerEntry): { label: string; color: string; selectable: boolean } {
  if (server.target_owns) return { label: 'Owner', color: 'gray', selectable: false };
  if (server.unavailable) return { label: server.unavailable, color: 'orange', selectable: false };
  if (server.target_permissions) {
    const count = server.target_permissions.length;
    return {
      label: `Shared (${count} permission${count === 1 ? '' : 's'})`,
      color: 'green',
      selectable: server.can_update || server.can_remove,
    };
  }
  return { label: 'Not shared', color: 'gray', selectable: server.can_add };
}

export default function BulkSharePage() {
  const { addToast } = useToast();
  const queryClient = useQueryClient();
  const availablePermissions = useGlobalStore((state) => state.availablePermissions);
  const setAvailablePermissions = useGlobalStore((state) => state.setAvailablePermissions);
  const captcha = useCaptcha();

  const [search, setSearch] = useState('');
  const [debouncedSearch] = useDebouncedValue(search.trim(), 250);
  const [person, setPerson] = useState<Person | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [permissions, setPermissions] = useState<string[]>([]);
  const [busy, setBusy] = useState<'add' | 'update' | 'remove' | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [results, setResults] = useState<Record<string, Outcome>>({});

  useEffect(() => {
    getPermissions().then(setAvailablePermissions);
  }, []);

  const { data: people } = useQuery({
    queryKey: ['dev.tylerbravin.bulkshare', 'users', debouncedSearch],
    queryFn: async () =>
      (
        await axiosInstance.get<{ users: Person[]; scope: string }>(`${API}/users`, {
          params: { search: debouncedSearch },
        })
      ).data,
    placeholderData: keepPreviousData,
  });

  const serversKey = ['dev.tylerbravin.bulkshare', 'servers', person?.uuid ?? null];
  const {
    data: servers,
    error: serversError,
    isLoading: serversLoading,
  } = useQuery({
    queryKey: serversKey,
    queryFn: async () =>
      (await axiosInstance.get<{ servers: ServerEntry[] }>(`${API}/servers`, { params: { user: person?.uuid } })).data
        .servers,
    enabled: !!person,
  });

  // A new person starts with a clean slate.
  useEffect(() => {
    setSelected(new Set());
    setResults({});
  }, [person?.uuid]);

  const peopleOptions = useMemo(() => {
    const list = [...(people?.users ?? [])];
    if (person && !list.some((p) => p.uuid === person.uuid)) list.unshift(person);
    return list;
  }, [people, person]);

  const byUuid = useMemo(() => new Map((servers ?? []).map((s) => [s.uuid, s])), [servers]);
  const chosen = [...selected].map((uuid) => byUuid.get(uuid)).filter((s): s is ServerEntry => !!s);
  const toAdd = chosen.filter((s) => !s.target_permissions && s.can_add);
  const toUpdate = chosen.filter((s) => !!s.target_permissions && s.can_update);
  const toRemove = chosen.filter((s) => !!s.target_permissions && s.can_remove);
  const selectable = (servers ?? []).filter((s) => statusOf(s).selectable);
  const allSelected = selectable.length > 0 && selectable.every((s) => selected.has(s.uuid));

  // Ticking servers they're already on fills in their current permissions, as long as
  // they're the same everywhere. Otherwise the picker starts empty.
  const updateKey = toUpdate.map((s) => s.uuid).join(',');
  const sameOnAll = useMemo(() => {
    const sets = toUpdate.map((s) => [...(s.target_permissions ?? [])].sort().join(','));
    return sets.length > 0 && sets.every((set) => set === sets[0]);
  }, [updateKey, servers]);
  useEffect(() => {
    if (toUpdate.length === 0) return;
    setPermissions(sameOnAll ? [...(toUpdate[0].target_permissions ?? [])] : []);
  }, [updateKey]);

  const toggle = (uuid: string, on: boolean) =>
    setSelected((current) => {
      const next = new Set(current);
      if (on) next.add(uuid);
      else next.delete(uuid);
      return next;
    });

  const finish = (outcomes: Outcome[], verb: string) => {
    setResults(Object.fromEntries(outcomes.map((o) => [o.server, o])));
    const done = outcomes.filter((o) => o.ok).length;
    const failed = outcomes.length - done;
    addToast(
      failed === 0
        ? `${verb} ${person?.username} on ${done} server${done === 1 ? '' : 's'}.`
        : `${verb} on ${done}, ${failed} failed. See the list for why.`,
      failed === 0 ? 'success' : 'warning',
    );
    setSelected(new Set());
    queryClient.invalidateQueries({ queryKey: serversKey });
    // Subuser lists the panel has cached for these servers are now out of date.
    queryClient.invalidateQueries({ queryKey: ['server'] });
  };

  const add = async () => {
    if (!person || toAdd.length === 0) return;
    setBusy('add');
    try {
      const token = await captcha.getToken();
      const { data } = await axiosInstance.post<{ results: Outcome[] }>(`${API}/add`, {
        user: person.uuid,
        servers: toAdd.map((s) => s.uuid),
        permissions,
        captcha: token,
      });
      finish(data.results, 'Added');
    } catch (err) {
      addToast(httpErrorToHuman(err), 'error');
    } finally {
      setBusy(null);
    }
  };

  const update = async () => {
    if (!person || toUpdate.length === 0) return;
    setBusy('update');
    try {
      const { data } = await axiosInstance.post<{ results: Outcome[] }>(`${API}/update`, {
        user: person.uuid,
        servers: toUpdate.map((s) => s.uuid),
        permissions,
      });
      finish(data.results, 'Updated');
    } catch (err) {
      addToast(httpErrorToHuman(err), 'error');
    } finally {
      setBusy(null);
    }
  };

  const remove = async () => {
    if (!person || toRemove.length === 0) return;
    setBusy('remove');
    try {
      const { data } = await axiosInstance.post<{ results: Outcome[] }>(`${API}/remove`, {
        user: person.uuid,
        servers: toRemove.map((s) => s.uuid),
      });
      finish(data.results, 'Removed');
    } catch (err) {
      addToast(httpErrorToHuman(err), 'error');
    } finally {
      setBusy(null);
      setConfirmRemove(false);
    }
  };

  return (
    <AccountContentContainer
      title='Bulk Share'
      subtitle='Add someone as a subuser on several of your servers at once, or take them off all of them.'
    >
      <ConfirmationModal
        title='Remove subuser'
        confirm='Remove'
        opened={confirmRemove}
        onClose={() => setConfirmRemove(false)}
        onConfirmed={remove}
      >
        Remove {person?.username} from {toRemove.length} server{toRemove.length === 1 ? '' : 's'}? They lose access
        straight away.
      </ConfirmationModal>

      <Select
        label='Person'
        description={
          people?.scope === 'all'
            ? 'Searching every account on the panel.'
            : 'Showing people you already share a server with. To add someone new, use Create on a server’s Subusers tab first.'
        }
        placeholder='Search by username or email'
        searchable
        clearable
        searchValue={search}
        onSearchChange={setSearch}
        filter={({ options }) => options}
        data={peopleOptions.map((p) => ({ value: p.uuid, label: p.username }))}
        value={person?.uuid ?? null}
        onChange={(uuid) => setPerson(peopleOptions.find((p) => p.uuid === uuid) ?? null)}
        renderOption={({ option }) => {
          const p = peopleOptions.find((x) => x.uuid === option.value);
          return p ? (
            <Group gap='sm' wrap='nowrap'>
              <Avatar size={28} src={p.avatar ?? undefined} name={p.username} />
              <div>
                <Text size='sm' fw={500}>
                  {p.username}
                </Text>
                <Text size='xs' c='dimmed'>
                  {p.email}
                </Text>
              </div>
            </Group>
          ) : (
            option.label
          );
        }}
        mb='lg'
      />

      {!person ? null : serversError ? (
        <Alert color='red'>{httpErrorToHuman(serversError)}</Alert>
      ) : serversLoading || !servers ? (
        <Spinner.Centered />
      ) : servers.length === 0 ? (
        <Alert color='blue'>You don't own or share any servers yet.</Alert>
      ) : (
        <>
          <Table className='tb-bulk-share' verticalSpacing='xs' highlightOnHover>
            <Table.Thead>
              <Table.Tr>
                <Table.Th w={40}>
                  <Checkbox
                    aria-label='Select all'
                    checked={allSelected}
                    indeterminate={selected.size > 0 && !allSelected}
                    disabled={selectable.length === 0}
                    onChange={(e) =>
                      setSelected(e.currentTarget.checked ? new Set(selectable.map((s) => s.uuid)) : new Set())
                    }
                  />
                </Table.Th>
                <Table.Th>Server</Table.Th>
                <Table.Th>Owner</Table.Th>
                <Table.Th>{person.username}</Table.Th>
                <Table.Th>Result</Table.Th>
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {servers.map((server) => {
                const status = statusOf(server);
                const outcome = results[server.uuid];
                return (
                  <Table.Tr key={server.uuid}>
                    <Table.Td>
                      <Checkbox
                        aria-label={`Select ${server.name}`}
                        checked={selected.has(server.uuid)}
                        disabled={!status.selectable}
                        onChange={(e) => toggle(server.uuid, e.currentTarget.checked)}
                      />
                    </Table.Td>
                    <Table.Td>
                      <Text size='sm' fw={500}>
                        {server.name}
                      </Text>
                      <Text size='xs' c='dimmed'>
                        {server.egg}
                      </Text>
                    </Table.Td>
                    <Table.Td>
                      <Text size='sm'>{server.owner}</Text>
                    </Table.Td>
                    <Table.Td>
                      {server.target_permissions ? (
                        <Popover position='bottom-start' withArrow shadow='md'>
                          <Popover.Target>
                            <UnstyledButton aria-label={`${person.username}'s permissions on ${server.name}`}>
                              <Badge color={status.color} variant='light' style={{ cursor: 'pointer' }}>
                                {status.label}
                              </Badge>
                            </UnstyledButton>
                          </Popover.Target>
                          <Popover.Dropdown>
                            <Text size='xs' c='dimmed' mb='xs'>
                              {person.username} on {server.name}
                            </Text>
                            {server.target_permissions.length === 0 ? (
                              <Text size='sm'>No permissions</Text>
                            ) : (
                              <Stack gap={4} className='tb-bulk-share__perm-list'>
                                {[...server.target_permissions].sort().map((permission) => (
                                  <Code key={permission}>{permission}</Code>
                                ))}
                              </Stack>
                            )}
                          </Popover.Dropdown>
                        </Popover>
                      ) : (
                        <Badge color={status.color} variant='light'>
                          {status.label}
                        </Badge>
                      )}
                    </Table.Td>
                    <Table.Td>
                      {outcome &&
                        (outcome.ok ? (
                          <Text size='sm' c='green'>
                            <FontAwesomeIcon icon={faCircleCheck} /> Done
                          </Text>
                        ) : (
                          <Text size='sm' c='red'>
                            <FontAwesomeIcon icon={faCircleXmark} /> {outcome.error}
                          </Text>
                        ))}
                    </Table.Td>
                  </Table.Tr>
                );
              })}
            </Table.Tbody>
          </Table>

          {selected.size > MAX_BATCH && (
            <Alert color='orange' mt='md'>
              At most {MAX_BATCH} servers can be changed at once. Untick some and do the rest after.
            </Alert>
          )}

          {(toAdd.length > 0 || toUpdate.length > 0) && (
            <div className='tb-bulk-share__permissions'>
              {toUpdate.length > 1 && !sameOnAll && (
                <Alert color='blue' mb='md'>
                  {person.username} has different permissions on the servers you ticked. Choose the set they should have
                  on all of them.
                </Alert>
              )}
              <PermissionSelector
                label={`Permissions for ${person.username} on ${[
                  toAdd.length > 0 && `the ${plural(toAdd.length)} you're adding them to`,
                  toUpdate.length > 0 && `the ${plural(toUpdate.length)} you're updating`,
                ]
                  .filter(Boolean)
                  .join(' and ')}`}
                permissionsMapType='serverPermissions'
                permissions={availablePermissions.serverPermissions}
                selectedPermissions={permissions}
                setSelectedPermissions={(next) => setPermissions(Array.from(next))}
              />
            </div>
          )}

          <Group mt='lg' justify='space-between'>
            <div>{toAdd.length > 0 && <Captcha {...captcha.props} />}</div>
            <Group gap='sm'>
              <Button
                color='red'
                variant='light'
                leftSection={<FontAwesomeIcon icon={faUserMinus} />}
                disabled={toRemove.length === 0 || selected.size > MAX_BATCH || busy !== null}
                loading={busy === 'remove'}
                onClick={() => setConfirmRemove(true)}
              >
                Remove from {toRemove.length}
              </Button>
              <Button
                variant='light'
                leftSection={<FontAwesomeIcon icon={faPen} />}
                disabled={toUpdate.length === 0 || selected.size > MAX_BATCH || busy !== null}
                loading={busy === 'update'}
                onClick={update}
              >
                Update {toUpdate.length}
              </Button>
              <Button
                leftSection={<FontAwesomeIcon icon={faPlus} />}
                disabled={toAdd.length === 0 || selected.size > MAX_BATCH || busy !== null || !captcha.isValid}
                loading={busy === 'add'}
                onClick={add}
              >
                Add to {toAdd.length}
              </Button>
            </Group>
          </Group>
        </>
      )}
    </AccountContentContainer>
  );
}

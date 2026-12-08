use serde::{Deserialize, Serialize};
use shared::State;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

/// The most servers one request may change.
pub const MAX_BATCH: usize = 25;

/// What happened on one server.
#[derive(ToSchema, Serialize)]
pub struct Outcome {
    server: uuid::Uuid,
    ok: bool,
    error: Option<String>,
}

impl Outcome {
    fn ok(server: uuid::Uuid) -> Self {
        Self {
            server,
            ok: true,
            error: None,
        }
    }

    fn failed(server: uuid::Uuid, error: impl Into<String>) -> Self {
        Self {
            server,
            ok: false,
            error: Some(error.into()),
        }
    }
}

#[derive(ToSchema, Serialize)]
pub struct Response {
    results: Vec<Outcome>,
}

#[derive(ToSchema, Deserialize)]
pub struct Target {
    /// The person to add or remove.
    user: uuid::Uuid,
    /// The servers to change, at most 25.
    servers: Vec<uuid::Uuid>,
}

/// Rejects an empty or oversized server list and drops duplicates, keeping the order.
fn checked_servers(mut servers: Vec<uuid::Uuid>) -> Result<Vec<uuid::Uuid>, String> {
    let mut seen = std::collections::HashSet::new();
    servers.retain(|uuid| seen.insert(*uuid));

    match servers.len() {
        0 => Err("choose at least one server".into()),
        n if n > MAX_BATCH => Err(format!("at most {MAX_BATCH} servers at once")),
        _ => Ok(servers),
    }
}

/// The person being shared with, if they exist.
async fn find_person(
    state: &State,
    uuid: uuid::Uuid,
) -> Result<Option<(String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT username, email FROM users WHERE uuid = $1")
        .bind(uuid)
        .fetch_optional(state.database.read())
        .await
}

mod add {
    use axum::http::StatusCode;
    use serde::Deserialize;
    use shared::{
        ApiError, GetState,
        models::{
            CreatableModel,
            server::{Server, ServerActivityLogger},
            server_subuser::{CreateServerSubuserOptions, ServerSubuser},
            user::{GetPermissionManager, GetUser, GetUserImpersonator},
        },
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    use super::{Outcome, Response, Target};

    #[derive(ToSchema, Deserialize)]
    pub struct Payload {
        #[serde(flatten)]
        target: Target,
        /// The subuser permissions to give on every server.
        permissions: Vec<compact_str::CompactString>,
        captcha: Option<String>,
    }

    #[utoipa::path(post, path = "/add", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
        (status = NOT_FOUND, body = ApiError),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        user: GetUser,
        user_impersonator: GetUserImpersonator,
        ip: shared::GetIp,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        let servers = match super::checked_servers(data.target.servers) {
            Ok(servers) => servers,
            Err(error) => {
                return ApiResponse::error(&error)
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
        };
        if shared::permissions::validate_server_permissions(&data.permissions, &()).is_err() {
            return ApiResponse::error("permissions: unknown permission")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        // One rate-limit hit and one captcha for the whole batch, using the panel's own
        // limit for adding subusers.
        let ratelimit = state
            .settings
            .get_as(|s| s.ratelimits.client_servers_subusers_create)
            .await?;
        state
            .cache
            .ratelimit(
                "dev.tylerbravin.bulkshare/add:user",
                ratelimit.hits,
                ratelimit.window_seconds,
                user.uuid.to_string(),
            )
            .await?;
        let ip_addr = ip.0;
        if let Err(error) = state.captcha.verify(ip, data.captcha).await {
            return ApiResponse::error(&error)
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        let Some((username, email)) = super::find_person(&state, data.target.user).await? else {
            return ApiResponse::error("user not found")
                .with_status(StatusCode::NOT_FOUND)
                .ok();
        };
        let max_subusers = state.settings.get().await?.server.max_subuser_count as i64;

        let mut results = Vec::with_capacity(servers.len());
        for uuid in servers {
            // The same checks, in the same order, as the panel's POST .../subusers.
            let Some(server) =
                Server::by_user_identifier(&state.database, &permissions, &uuid.to_string())
                    .await?
            else {
                results.push(Outcome::failed(uuid, "server not found"));
                continue;
            };
            let on_server = permissions.for_server(&server);

            if let Some(reason) = server.unavailable_reason()
                && !(server.suspended && permissions.has_admin_permission("servers.update").is_ok())
            {
                results.push(Outcome::failed(uuid, reason));
                continue;
            }
            if on_server.has_server_permission("subusers.create").is_err() {
                results.push(Outcome::failed(uuid, "you can't add subusers here"));
                continue;
            }
            if let Some(missing) = on_server.missing_server_permission(&data.permissions) {
                results.push(Outcome::failed(
                    uuid,
                    format!("you don't have {missing} here, so you can't give it"),
                ));
                continue;
            }
            if server.owner.uuid == data.target.user {
                results.push(Outcome::failed(
                    uuid,
                    format!("{username} owns this server"),
                ));
                continue;
            }

            let lock = state
                .cache
                .lock(
                    format!("servers::{}::subusers", server.uuid),
                    Some(30),
                    Some(5000),
                )
                .await?;

            if ServerSubuser::count_by_server_uuid(&state.database, server.uuid).await?
                >= max_subusers
            {
                results.push(Outcome::failed(uuid, "subuser limit reached"));
                continue;
            }

            let options = CreateServerSubuserOptions {
                server: &server,
                email: email.as_str().into(),
                permissions: data.permissions.clone(),
                // A subuser can't see files their sharer can't.
                ignored_files: server.subuser_ignored_files.clone().unwrap_or_default(),
            };
            let created = ServerSubuser::create(&state, options).await;
            drop(lock);

            match created {
                Ok(subuser) => {
                    ServerActivityLogger {
                        state: state.0.clone(),
                        server_uuid: server.uuid,
                        user_uuid: user.uuid,
                        impersonator_uuid: user_impersonator.as_ref().map(|i| i.uuid),
                        user_admin: user.admin,
                        user_owner: user.uuid == server.owner.uuid,
                        user_subuser: server.subuser_permissions.is_some(),
                        api_key_uuid: None,
                        ip: ip_addr,
                    }
                    .log(
                        "server:subuser.create",
                        serde_json::json!({
                            "username": subuser.user.username,
                            "email": subuser.user.email,
                            "permissions": subuser.permissions,
                            "via": "dev.tylerbravin.bulkshare",
                        }),
                    )
                    .await;
                    results.push(Outcome::ok(uuid));
                }
                Err(err) if err.is_unique_violation() => {
                    results.push(Outcome::failed(uuid, "already a subuser here"));
                }
                Err(shared::database::DatabaseError::Sqlx(sqlx::Error::InvalidArgument(err))) => {
                    results.push(Outcome::failed(uuid, err));
                }
                Err(err) => return ApiResponse::from(err).ok(),
            }
        }

        ApiResponse::new_serialized(Response { results }).ok()
    }
}

mod remove {
    use axum::http::StatusCode;
    use shared::{
        ApiError, GetState,
        models::{
            DeletableModel,
            server::{Server, ServerActivityLogger},
            server_subuser::ServerSubuser,
            user::{GetPermissionManager, GetUser, GetUserImpersonator},
        },
        response::{ApiResponse, ApiResponseResult},
    };

    use super::{Outcome, Response, Target};

    #[utoipa::path(post, path = "/remove", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
    ), request_body = inline(Target))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        user: GetUser,
        user_impersonator: GetUserImpersonator,
        ip: shared::GetIp,
        shared::Payload(data): shared::Payload<Target>,
    ) -> ApiResponseResult {
        let servers = match super::checked_servers(data.servers) {
            Ok(servers) => servers,
            Err(error) => {
                return ApiResponse::error(&error)
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
        };

        let mut results = Vec::with_capacity(servers.len());
        for uuid in servers {
            // The same checks as the panel's DELETE .../subusers/{subuser}.
            let Some(server) =
                Server::by_user_identifier(&state.database, &permissions, &uuid.to_string())
                    .await?
            else {
                results.push(Outcome::failed(uuid, "server not found"));
                continue;
            };
            let on_server = permissions.for_server(&server);

            if let Some(reason) = server.unavailable_reason()
                && !(server.suspended && permissions.has_admin_permission("servers.update").is_ok())
            {
                results.push(Outcome::failed(uuid, reason));
                continue;
            }
            if on_server.has_server_permission("subusers.delete").is_err() {
                results.push(Outcome::failed(uuid, "you can't remove subusers here"));
                continue;
            }
            let Some(subuser) =
                ServerSubuser::by_server_uuid_user_uuid(&state.database, server.uuid, data.user)
                    .await?
            else {
                results.push(Outcome::failed(uuid, "not a subuser here"));
                continue;
            };

            subuser.delete(&state, ()).await?;

            ServerActivityLogger {
                state: state.0.clone(),
                server_uuid: server.uuid,
                user_uuid: user.uuid,
                impersonator_uuid: user_impersonator.as_ref().map(|i| i.uuid),
                user_admin: user.admin,
                user_owner: user.uuid == server.owner.uuid,
                user_subuser: server.subuser_permissions.is_some(),
                api_key_uuid: None,
                ip: ip.0,
            }
            .log(
                "server:subuser.delete",
                serde_json::json!({
                    "username": subuser.user.username,
                    "email": subuser.user.email,
                    "via": "dev.tylerbravin.bulkshare",
                }),
            )
            .await;
            results.push(Outcome::ok(uuid));
        }

        ApiResponse::new_serialized(Response { results }).ok()
    }
}

mod update {
    use axum::http::StatusCode;
    use serde::Deserialize;
    use shared::{
        ApiError, GetState,
        models::{
            UpdatableModel,
            server::{Server, ServerActivityLogger},
            server_subuser::{ServerSubuser, UpdateServerSubuserOptions},
            user::{GetPermissionManager, GetUser, GetUserImpersonator},
        },
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    use super::{Outcome, Response, Target};

    #[derive(ToSchema, Deserialize)]
    pub struct Payload {
        #[serde(flatten)]
        target: Target,
        /// Their new subuser permissions on every server. Replaces what they had.
        permissions: Vec<compact_str::CompactString>,
    }

    #[utoipa::path(post, path = "/update", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = ApiError),
        (status = UNAUTHORIZED, body = ApiError),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        user: GetUser,
        user_impersonator: GetUserImpersonator,
        ip: shared::GetIp,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        let servers = match super::checked_servers(data.target.servers) {
            Ok(servers) => servers,
            Err(error) => {
                return ApiResponse::error(&error)
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
        };
        if shared::permissions::validate_server_permissions(&data.permissions, &()).is_err() {
            return ApiResponse::error("permissions: unknown permission")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }
        if data.target.user == user.uuid {
            return ApiResponse::error("you can't change your own permissions")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        let mut results = Vec::with_capacity(servers.len());
        for uuid in servers {
            // The same checks as the panel's PATCH .../subusers/{subuser}.
            let Some(server) =
                Server::by_user_identifier(&state.database, &permissions, &uuid.to_string())
                    .await?
            else {
                results.push(Outcome::failed(uuid, "server not found"));
                continue;
            };
            let on_server = permissions.for_server(&server);

            if let Some(reason) = server.unavailable_reason()
                && !(server.suspended && permissions.has_admin_permission("servers.update").is_ok())
            {
                results.push(Outcome::failed(uuid, reason));
                continue;
            }
            if on_server.has_server_permission("subusers.update").is_err() {
                results.push(Outcome::failed(uuid, "you can't change subusers here"));
                continue;
            }
            if let Some(missing) = on_server.missing_server_permission(&data.permissions) {
                results.push(Outcome::failed(
                    uuid,
                    format!("you don't have {missing} here, so you can't give it"),
                ));
                continue;
            }
            let Some(mut subuser) = ServerSubuser::by_server_uuid_user_uuid(
                &state.database,
                server.uuid,
                data.target.user,
            )
            .await?
            else {
                results.push(Outcome::failed(uuid, "not a subuser here"));
                continue;
            };
            if let Some(own_ignored) = &server.subuser_ignored_files
                && !subuser.ignored_files.ends_with(own_ignored)
            {
                results.push(Outcome::failed(
                    uuid,
                    "they can see files you can't, so you can't change them",
                ));
                continue;
            }

            subuser
                .update(
                    &state,
                    UpdateServerSubuserOptions {
                        permissions: Some(data.permissions.clone()),
                        ignored_files: None,
                    },
                )
                .await?;

            ServerActivityLogger {
                state: state.0.clone(),
                server_uuid: server.uuid,
                user_uuid: user.uuid,
                impersonator_uuid: user_impersonator.as_ref().map(|i| i.uuid),
                user_admin: user.admin,
                user_owner: user.uuid == server.owner.uuid,
                user_subuser: server.subuser_permissions.is_some(),
                api_key_uuid: None,
                ip: ip.0,
            }
            .log(
                "server:subuser.update",
                serde_json::json!({
                    "username": subuser.user.username,
                    "email": subuser.user.email,
                    "permissions": subuser.permissions,
                    "ignored_files": subuser.ignored_files,
                    "via": "dev.tylerbravin.bulkshare",
                }),
            )
            .await;
            results.push(Outcome::ok(uuid));
        }

        ApiResponse::new_serialized(Response { results }).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(add::route))
        .routes(routes!(update::route))
        .routes(routes!(remove::route))
        .with_state(state.clone())
}

#[cfg(test)]
mod tests {
    use super::{MAX_BATCH, checked_servers};

    #[test]
    fn server_list_is_deduplicated_and_bounded() {
        let a = uuid::Uuid::from_u128(1);
        let b = uuid::Uuid::from_u128(2);
        assert_eq!(checked_servers(vec![a, b, a]).unwrap(), vec![a, b]);
        assert!(checked_servers(Vec::new()).is_err());
        let too_many = (0..=MAX_BATCH as u128).map(uuid::Uuid::from_u128).collect();
        assert!(checked_servers(too_many).is_err());
    }
}

use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

/// The most servers listed. People with more than this many shared servers are rare.
pub const MAX_SERVERS: i64 = 200;

mod list {
    use axum::extract::Query;
    use serde::{Deserialize, Serialize};
    use shared::{
        ApiError, GetState,
        models::{
            server::Server,
            server_subuser::ServerSubuser,
            user::{GetPermissionManager, GetUser},
        },
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::{IntoParams, ToSchema};

    #[derive(Deserialize, IntoParams)]
    pub struct Params {
        /// The person being shared with. When given, each server says whether they're
        /// already on it.
        user: Option<uuid::Uuid>,
    }

    #[derive(ToSchema, Serialize)]
    struct Entry {
        uuid: uuid::Uuid,
        uuid_short: String,
        name: String,
        owner: String,
        egg: String,
        /// You can add subusers here (`subusers.create`).
        can_add: bool,
        /// You can change subusers' permissions here (`subusers.update`).
        can_update: bool,
        /// You can remove subusers here (`subusers.delete`).
        can_remove: bool,
        /// Why nothing can be changed right now, e.g. "server is suspended".
        unavailable: Option<&'static str>,
        /// The person owns this server, so they can't be a subuser on it.
        target_owns: bool,
        /// The person's permissions here, if they're already a subuser.
        target_permissions: Option<Vec<compact_str::CompactString>>,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        servers: Vec<Entry>,
    }

    #[utoipa::path(get, path = "/servers", params(Params), responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        user: GetUser,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        // Servers you own or are a subuser on. Each one is then loaded and checked the same
        // way the panel does for its own server routes.
        let candidates: Vec<uuid::Uuid> = sqlx::query_scalar(
            r#"
            SELECT uuid FROM (
                SELECT servers.uuid, servers.name FROM servers WHERE servers.owner_uuid = $1
                UNION
                SELECT servers.uuid, servers.name FROM servers
                    JOIN server_subusers ON server_subusers.server_uuid = servers.uuid
                    WHERE server_subusers.user_uuid = $1
            ) AS mine
            ORDER BY name, uuid
            LIMIT $2
            "#,
        )
        .bind(user.uuid)
        .bind(super::MAX_SERVERS)
        .fetch_all(state.database.read())
        .await?;

        let mut servers = Vec::with_capacity(candidates.len());
        for uuid in candidates {
            let Some(server) =
                Server::by_user_identifier(&state.database, &permissions, &uuid.to_string())
                    .await?
            else {
                continue;
            };
            let on_server = permissions.for_server(&server);

            let unavailable = server.unavailable_reason().filter(|_| {
                !(server.suspended && permissions.has_admin_permission("servers.update").is_ok())
            });

            let (target_owns, target_permissions) = match params.user {
                Some(target) if target == server.owner.uuid => (true, None),
                Some(target) => (
                    false,
                    ServerSubuser::by_server_uuid_user_uuid(&state.database, server.uuid, target)
                        .await?
                        .map(|subuser| subuser.permissions),
                ),
                None => (false, None),
            };

            servers.push(Entry {
                uuid: server.uuid,
                uuid_short: format!("{:08x}", server.uuid_short),
                name: server.name.to_string(),
                owner: server.owner.username.to_string(),
                egg: server.egg.name.to_string(),
                can_add: on_server.has_server_permission("subusers.create").is_ok(),
                can_update: on_server.has_server_permission("subusers.update").is_ok(),
                can_remove: on_server.has_server_permission("subusers.delete").is_ok(),
                unavailable,
                target_owns,
                target_permissions,
            });
        }

        ApiResponse::new_serialized(Response { servers }).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(list::route))
        .with_state(state.clone())
}

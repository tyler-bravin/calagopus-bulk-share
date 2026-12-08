use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

/// Escapes `%`, `_` and `\` so a search term is matched literally by `ILIKE ... ESCAPE '\'`.
fn like_pattern(search: &str) -> String {
    let mut escaped = String::with_capacity(search.len() + 2);
    escaped.push('%');
    for c in search.chars() {
        if matches!(c, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped.push('%');
    escaped
}

mod search {
    use axum::extract::Query;
    use serde::{Deserialize, Serialize};
    use shared::{
        ApiError, GetState,
        models::user::{GetPermissionManager, GetUser},
        response::{ApiResponse, ApiResponseResult},
    };
    use sqlx::Row;
    use utoipa::{IntoParams, ToSchema};

    #[derive(Deserialize, IntoParams)]
    pub struct Params {
        /// Part of a username or email. Empty lists the first matches.
        #[serde(default)]
        search: String,
    }

    #[derive(ToSchema, Serialize)]
    struct Person {
        uuid: uuid::Uuid,
        username: String,
        email: String,
        avatar: Option<String>,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        users: Vec<Person>,
        /// `all` for admins with `users.read`, `shared` for everyone else.
        scope: &'static str,
    }

    // $1 requester, $2 ILIKE pattern, $3 requester can see everyone. The same rule as the
    // Subuser Picker: without $3, only people who already share a server with the requester.
    const SQL: &str = r#"
        SELECT users.uuid, users.username, users.email, users.avatar
        FROM users
        WHERE (users.username ILIKE $2 ESCAPE '\' OR users.email ILIKE $2 ESCAPE '\')
            AND users.uuid <> $1
            AND ($3 OR users.uuid IN (
                SELECT servers.owner_uuid FROM servers
                    JOIN server_subusers ON server_subusers.server_uuid = servers.uuid
                    WHERE server_subusers.user_uuid = $1
                UNION
                SELECT server_subusers.user_uuid FROM server_subusers
                    JOIN servers ON servers.uuid = server_subusers.server_uuid
                    WHERE servers.owner_uuid = $1
                UNION
                SELECT others.user_uuid FROM server_subusers mine
                    JOIN server_subusers others ON others.server_uuid = mine.server_uuid
                    WHERE mine.user_uuid = $1
            ))
        ORDER BY users.username
        LIMIT 10
    "#;

    #[utoipa::path(get, path = "/users", params(Params), responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = ApiError),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        user: GetUser,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        let see_everyone = permissions.has_admin_permission("users.read").is_ok();
        let search: String = params.search.trim().chars().take(255).collect();

        let rows = sqlx::query(SQL)
            .bind(user.uuid)
            .bind(super::like_pattern(&search))
            .bind(see_everyone)
            .fetch_all(state.database.read())
            .await?;

        let urls = state.storage.retrieve_urls().await?;
        let mut users = Vec::with_capacity(rows.len());
        for row in rows {
            let avatar: Option<String> = row.try_get("avatar")?;
            users.push(Person {
                uuid: row.try_get("uuid")?,
                username: row.try_get("username")?,
                email: row.try_get("email")?,
                avatar: avatar.map(|a| urls.get_url(a)),
            });
        }

        ApiResponse::new_serialized(Response {
            users,
            scope: if see_everyone { "all" } else { "shared" },
        })
        .ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(search::route))
        .with_state(state.clone())
}

#[cfg(test)]
mod tests {
    use super::like_pattern;

    #[test]
    fn escapes_like_wildcards() {
        assert_eq!(like_pattern("tyler"), "%tyler%");
        assert_eq!(like_pattern("a_b%c\\"), "%a\\_b\\%c\\\\%");
    }
}

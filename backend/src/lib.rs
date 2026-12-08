use shared::{
    State,
    extensions::{Extension, ExtensionRouteBuilder},
};

mod servers;
mod share;
mod users;

#[derive(Default)]
pub struct ExtensionStruct;

#[async_trait::async_trait]
impl Extension for ExtensionStruct {
    async fn initialize_router(
        &mut self,
        state: State,
        builder: ExtensionRouteBuilder,
    ) -> ExtensionRouteBuilder {
        // Served under /api/client/extensions/dev.tylerbravin.bulkshare
        builder.add_client_api_router(|router| {
            router.nest(
                "/extensions/dev.tylerbravin.bulkshare",
                users::router(&state)
                    .merge(servers::router(&state))
                    .merge(share::router(&state)),
            )
        })
    }
}

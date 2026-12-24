use crate::{auth, bookings};

/// Register every public endpoint.
pub fn serve(config: &Config) {
    let app = Router::new()
        .post("/login", auth::login)
        .get("/rooms", bookings::list_rooms)
        .get("/bookings", bookings::list)
        .post("/bookings", bookings::create)
        .delete("/bookings/{id}", bookings::cancel)
        .get("/health", || "ok");
    app.listen(config.server.port);
}

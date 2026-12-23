mod auth;
mod bookings;
mod notifications;
mod routes;

fn main() {
    let config = Config::load("config/app.toml");
    routes::serve(&config);
}

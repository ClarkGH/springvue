use actix_web::{get, App, HttpServer, Responder};

mod config;
mod error;

#[get("/")]
async fn hello() -> impl Responder {
    "Why hello there!"
}
// curl http://127.0.0.1:8080/ will return "Why hello there!"

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    HttpServer::new(|| {
        App::new()
            .service(hello)
    })
    .bind(("127.0.0.1", 8080))?
    .run()
    .await?;

    println!("General Kenobi!");

    Ok(())
}
// Server close will print "General Kenobi!"

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tonic_build::configure()
        .build_server(true)
        .build_client(false) // plugin only needs server side
        .compile(
            &["../proto/geyser.proto"],
            &["../proto"],
        )?;
    Ok(())
}
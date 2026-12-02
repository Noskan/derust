//! Compiles the `w2db.v1` gRPC client protobuf definitions via `protox` without requiring external `protoc`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let proto = "../w2db/proto/w2db/v1/w2db.proto";
    println!("cargo:rerun-if-changed={proto}");
    let fds = protox::compile([proto], ["../w2db/proto"])?;
    tonic_prost_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_fds(fds)?;
    Ok(())
}

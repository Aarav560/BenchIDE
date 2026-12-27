fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=proto");
    // protox replaces protoc, so nobody has to install it.
    let files = protox::compile(["cc/arduino/cli/commands/v1/commands.proto"], ["proto"])?;
    tonic_prost_build::configure().build_server(false).compile_fds(files)?;
    Ok(())
}

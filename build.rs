//! Generates the Meshtastic protobufs vendored under `protobufs/`, whose
//! upstream revision is in `protobufs/UPSTREAM_REV`;
//! `tools/update-protobufs.sh` replaces them.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The admin messages import everything else that is needed.
    let descriptors = protox::compile(["protobufs/meshtastic/admin.proto"], ["protobufs"])?;
    prost_build::compile_fds(descriptors)?;
    println!("cargo:rerun-if-changed=protobufs");
    Ok(())
}

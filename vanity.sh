RUSTFLAGS="-C target-cpu=native" cargo build --release
./target/release/keytool -e ./genkey vanity $1

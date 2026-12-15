use std::net::{IpAddr, SocketAddr};

pub fn get_addresses(array: Vec<&SocketAddr>) -> String {
    let mut output = Vec::new();
    let mut count: usize = 0;
    for socket in array {
        let working = match socket.ip() {
            IpAddr::V4(ip) => {
                if count != 0 {
                    ["/".to_string(), ip.to_string()].concat()
                } else {
                    ip.to_string()
                }
            }
            IpAddr::V6(ip) => {
                if count != 0 {
                    ["/".to_string(), ip.to_string()].concat()
                } else {
                    ip.to_string()
                }
            }
        };
        let working = [working, format!(":{}", socket.port())].concat();
        count += 1;
        output.push(working);
    }

    output.concat()
}

pub fn socket_addrs_to_ip_bytes<'a>(addrs: impl Iterator<Item = &'a SocketAddr>) -> Vec<([u8; 16], u16)> {
    addrs
        .map(|a| match a {
            SocketAddr::V4(add) => {
                let b = add.ip().octets();
                let bytes = [b[0], b[1], b[2], b[3], 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                (bytes, add.port())
            }
            SocketAddr::V6(add) => (add.ip().octets(), add.port()),
        })
        .collect()
}

// A response per request, built in the thread's own lake. No allocation
// after the first request, no capacity to guess, no copy.
//
//     cargo run --example http_response

use lake::with_lake;

fn respond(id: u64, body: &str, out: &mut Vec<u8>) {
    with_lake(|lake| {
        let mut r = lake.droplet();
        r.push_str("HTTP/1.1 200 OK\r\nServer: lake\r\nX-Request-Id: ");
        r.write_u64(id);
        r.push_str("\r\nContent-Length: ");
        r.write_u64(body.len() as u64);
        r.push_str("\r\n\r\n");
        r.push_str(body);
        // In a server this would go to the socket. The lake is emptied by
        // the next call, so the bytes have to leave now.
        out.extend_from_slice(r.finish());
    });
}

fn main() {
    let mut wire = Vec::new();
    for id in 1..=3 {
        respond(id, "Hello, World!", &mut wire);
        wire.extend_from_slice(b"\n\n");
    }
    print!("{}", String::from_utf8_lossy(&wire));
}

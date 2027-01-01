use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub struct LocalHttpServer {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LocalHttpServer {
    pub fn start<F>(handler: F) -> Self
    where
        F: Fn(&str) -> (&'static str, &'static str, Vec<u8>) + Send + 'static,
    {
        Self::start_with_request(move |target, _raw_request| {
            let (status, content_type, body) = handler(target);
            (status, content_type, Vec::new(), body)
        })
    }

    pub fn start_with_request<F>(handler: F) -> Self
    where
        F: Fn(
                &str,
                &str,
            ) -> (
                &'static str,
                &'static str,
                Vec<(&'static str, String)>,
                Vec<u8>,
            ) + Send
            + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local smoke HTTP server");
        listener
            .set_nonblocking(true)
            .expect("set listener nonblocking");
        let port = listener.local_addr().expect("local_addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_for_server = stop.clone();

        let thread = std::thread::spawn(move || {
            while !stop_for_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let target = req
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("/");

                        let (status, content_type, extra_headers, body) = handler(target, &req);
                        let mut header = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n",
                            body.len()
                        );
                        for (name, value) in extra_headers {
                            use std::fmt::Write as _;
                            let _ = write!(header, "{name}: {value}\r\n");
                        }
                        header.push_str("Connection: close\r\n\r\n");
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            port,
            stop,
            thread: Some(thread),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LocalHttpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

//! Uploads to real servers, which `tools/test-servers.sh` starts.

use pickpic_core::naming::Context;
use pickpic_core::server::{Login, Problem, Protocol, Server};
use pickpic_core::timezone::Zone;
use pickpic_core::upload::Source;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;

fn context() -> Context {
    Context { counter: 7, ..Context::now(0, 0, Zone::System) }
}

/// Uploads it and returns the link.
fn send(server: &Server, password: Option<&str>, name: &str, content: &[u8]) -> anyhow::Result<String> {
    Ok(server.upload(password, &mut Source::from_bytes(name, content.to_vec()), &context())?.url)
}

fn problem(result: anyhow::Result<String>) -> Problem {
    let error = result.unwrap_err();
    error.downcast_ref::<Problem>().unwrap_or_else(|| panic!("{error:#}")).clone()
}

fn noise(size: u32) -> Vec<u8> {
    (0..size).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
}

const S3_SECRET: Option<&str> = Some("top/secret+key");

fn s3() -> Server {
    Server {
        protocol: Protocol::S3,
        host: "http://127.0.0.1:7070".into(),
        user: "tester".into(),
        bucket: "shots".into(),
        ..Server::default()
    }
}

#[test]
#[ignore = "needs a server"]
fn s3_takes_files() {
    let mut server = Server { folder: "/screens/".into(), subfolder: "%i/a b".into(), ..s3() };
    let content = noise(20_000_000);
    let link = send(&server, S3_SECRET, "圖 1+2.png", &content).unwrap();
    assert_eq!(link, "http://127.0.0.1:7070/shots/screens/7/a%20b/%E5%9C%96%201%2B2.png");
    assert!(std::fs::read("/srv/s3/shots/screens/7/a b/圖 1+2.png").unwrap() == content);

    server = Server { host: "http://s3.test:7070".into(), path_style: false, ..s3() };
    server.address = "https://cdn.example/x".into();
    assert_eq!(send(&server, S3_SECRET, "empty.txt", b"").unwrap(), "https://cdn.example/x/empty.txt");
    assert_eq!(std::fs::read("/srv/s3/shots/empty.txt").unwrap(), b"");
}

#[test]
#[ignore = "needs a server"]
fn s3_explains_what_is_wrong() {
    assert_eq!(problem(send(&s3(), None, "a", b"")), Problem::Password { refused: false });
    assert_eq!(problem(send(&s3(), Some("wrong"), "a", b"")), Problem::Password { refused: true });
    let failure = |server: Server| send(&server, S3_SECRET, "a", b"").unwrap_err().to_string();
    let unknown = failure(Server { user: "nobody".into(), ..s3() });
    assert!(unknown.starts_with("InvalidAccessKeyId: "), "{unknown}");
    let missing = failure(Server { bucket: "other".into(), ..s3() });
    assert!(missing.starts_with("NoSuchBucket: "), "{missing}");
    let elsewhere = failure(Server { host: "http://127.0.0.1:9".into(), ..s3() });
    assert!(elsewhere.starts_with("127.0.0.1:9: "), "{elsewhere}");
}

const PASSWORD: Option<&str> = Some("correct horse");
const HOME: &str = "/home/tester";

fn own(protocol: Protocol, port: u16) -> Server {
    Server { protocol, host: "127.0.0.1".into(), port, user: "tester".into(), ..Server::default() }
}

/// As the settings do after the user has compared the fingerprints.
fn confirmed(server: Server) -> Server {
    let Problem::Identity { fingerprint, changed: false } = problem(send(&server, PASSWORD, "a", b"")) else {
        panic!("it was accepted without asking")
    };
    Server { fingerprint, ..server }
}

#[test]
#[ignore = "needs a server"]
fn ftp_takes_files_with_and_without_encryption() {
    let content = noise(20_000_000);
    let servers =
        [confirmed(own(Protocol::Ftps, 2121)), confirmed(own(Protocol::FtpsImplicit, 2990)), own(Protocol::Ftp, 2122)];
    for server in servers {
        let id = server.port;
        let server = Server { folder: format!("up {id}/deep"), subfolder: "%i".into(), ..server };
        let link = send(&server, PASSWORD, "圖 1.png", &content).unwrap();
        let scheme = if id == 2990 { "ftps" } else { "ftp" };
        assert_eq!(link, format!("{scheme}://127.0.0.1:{id}/home/tester/up%20{id}/deep/7/%E5%9C%96%201.png"));
        assert!(std::fs::read(format!("{HOME}/up {id}/deep/7/圖 1.png")).unwrap() == content);

        let server = Server { folder: format!("/tmp/ftp-{id}"), subfolder: String::new(), ..server };
        assert_eq!(
            send(&server, PASSWORD, "empty", b"").unwrap(),
            format!("{scheme}://127.0.0.1:{id}/tmp/ftp-{id}/empty")
        );
        let tested = server.test(PASSWORD, &context()).unwrap();
        assert_eq!((tested.left, tested.unreachable), (None, None));
        let names: Vec<_> =
            std::fs::read_dir(format!("/tmp/ftp-{id}")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["empty"]);
    }
}

#[test]
#[ignore = "needs a server"]
fn ftp_explains_what_is_wrong() {
    let server = confirmed(own(Protocol::Ftps, 2121));
    assert_eq!(problem(send(&server, None, "a", b"")), Problem::Password { refused: false });
    assert_eq!(problem(send(&server, Some("wrong"), "a", b"")), Problem::Password { refused: true });
    let other = Server { fingerprint: "00:11".into(), ..server.clone() };
    assert!(matches!(problem(send(&other, PASSWORD, "a", b"")), Problem::Identity { changed: true, .. }));
    let failure = |server: Server| format!("{:#}", send(&server, PASSWORD, "a", b"").unwrap_err());
    let forbidden = failure(Server { folder: "/etc".into(), ..server.clone() });
    assert!(forbidden.starts_with("553 "), "{forbidden}");
    let nowhere = failure(Server { folder: "/etc/pickpic".into(), ..server.clone() });
    assert!(nowhere.starts_with("pickpic: 550 "), "{nowhere}");
    // One that insists on encryption, and one that does not offer any.
    let open = failure(own(Protocol::Ftp, 2121));
    assert!(open.starts_with("530 "), "{open}");
    let closed = failure(own(Protocol::Ftps, 2122));
    assert!(closed.starts_with("the server does not encrypt connections: 530 "), "{closed}");
}

#[test]
#[ignore = "needs a server"]
fn sftp_takes_files_with_every_login() {
    let content = noise(20_000_000);
    let server = confirmed(own(Protocol::Sftp, 2222));
    let server = Server { folder: "ssh/a b".into(), subfolder: "%i".into(), ..server };
    let link = send(&server, PASSWORD, "圖 1.png", &content).unwrap();
    assert_eq!(link, "sftp://127.0.0.1:2222/home/tester/ssh/a%20b/7/%E5%9C%96%201.png");
    assert!(std::fs::read(format!("{HOME}/ssh/a b/7/圖 1.png")).unwrap() == content);
    // Shorter than the one it replaces.
    send(&server, PASSWORD, "圖 1.png", b"short").unwrap();
    assert_eq!(std::fs::read(format!("{HOME}/ssh/a b/7/圖 1.png")).unwrap(), b"short");

    let server = Server { folder: "/tmp/ssh".into(), subfolder: String::new(), ..server };
    let open = Server { login: Login::Key, key_file: "/srv/key-open".into(), ..server.clone() };
    assert_eq!(send(&open, None, "open", b"").unwrap(), "sftp://127.0.0.1:2222/tmp/ssh/open");
    let locked = Server { login: Login::Key, key_file: "/srv/key-locked".into(), ..server.clone() };
    send(&locked, Some("my phrase"), "locked", b"").unwrap();
    send(&Server { login: Login::Agent, ..server.clone() }, None, "agent", b"").unwrap();
    let asking = Server { folder: "/tmp/ssh".into(), ..confirmed(own(Protocol::Sftp, 2223)) };
    send(&asking, PASSWORD, "asking", b"").unwrap();
    let tested = server.test(PASSWORD, &context()).unwrap();
    assert_eq!((tested.left, tested.unreachable), (None, None));
    let mut names: Vec<_> = std::fs::read_dir("/tmp/ssh").unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, ["agent", "asking", "locked", "open"]);

    assert!(send(&Server { folder: String::new(), ..server.clone() }, PASSWORD, "at home", b"").is_ok());
    assert!(Path::new(HOME).join("at home").exists());
}

#[test]
#[ignore = "needs a server"]
fn sftp_explains_what_is_wrong() {
    let server = confirmed(own(Protocol::Sftp, 2222));
    let key = |file: &str| Server { login: Login::Key, key_file: file.into(), ..server.clone() };
    let (missing, refused) = (Problem::Password { refused: false }, Problem::Password { refused: true });
    assert_eq!(problem(send(&server, None, "a", b"")), missing);
    assert_eq!(problem(send(&server, Some("wrong"), "a", b"")), refused);
    assert_eq!(problem(send(&key("/srv/key-locked"), None, "a", b"")), missing);
    assert_eq!(problem(send(&key("/srv/key-locked"), Some("wrong"), "a", b"")), refused);
    let asking = confirmed(own(Protocol::Sftp, 2223));
    assert_eq!(problem(send(&asking, Some("wrong"), "a", b"")), refused);
    let other = Server { fingerprint: "SHA256:x".into(), ..server.clone() };
    assert!(matches!(problem(send(&other, PASSWORD, "a", b"")), Problem::Identity { changed: true, .. }));

    let failure = |server: Server| format!("{:#}", send(&server, PASSWORD, "a", b"").unwrap_err());
    assert_eq!(failure(key("/srv/key-unknown")), "the server does not accept this key");
    assert!(failure(key("/srv/none")).starts_with("/srv/none: "));
    assert!(failure(key("/srv/cert.pem")).starts_with("/srv/cert.pem: "));
    let forbidden = failure(Server { folder: "/etc".into(), ..server.clone() });
    assert_eq!(forbidden, "/etc/a: Permission denied: Permission denied");
    let nowhere = failure(Server { folder: "/etc/x/y".into(), ..server.clone() });
    assert_eq!(nowhere, "/etc/x: Permission denied: Permission denied");
    assert!(failure(own(Protocol::Sftp, 9)).starts_with("127.0.0.1:9: "));
    // Something else that listens there.
    let web = failure(own(Protocol::Sftp, 7070));
    assert!(web.starts_with("127.0.0.1:7070: "), "{web}");
}

#[test]
#[ignore = "needs a server"]
fn a_test_leaves_nothing_behind() {
    let mut server = Server { folder: "tested".into(), ..s3() };
    let tested = server.test(S3_SECRET, &context()).unwrap();
    assert_eq!(tested.link, "http://127.0.0.1:7070/shots/tested/pickpic-test.txt");
    assert_eq!((tested.left, tested.unreachable), (None, None));
    assert!(!Path::new("/srv/s3/shots/tested/pickpic-test.txt").exists());
    // Reading needs a signature there, so this is not a public address.
    server.address = "http://127.0.0.1:7070/shots/tested".into();
    assert_eq!(server.test(S3_SECRET, &context()).unwrap().unreachable.unwrap(), "HTTP 403");

    // One that shows what is in the folder.
    let web = TcpListener::bind("127.0.0.1:0").unwrap();
    server.address = format!("http://{}", web.local_addr().unwrap());
    server.subfolder = "%i".into();
    let answers = std::thread::spawn(move || {
        let (mut client, _) = web.accept().unwrap();
        let mut request = [0; 4096];
        let n = client.read(&mut request).unwrap();
        let path = String::from_utf8_lossy(&request[..n]).split(' ').nth(1).unwrap().to_owned();
        let content = std::fs::read(format!("/srv/s3/shots/tested{path}")).unwrap();
        write!(client, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", content.len()).unwrap();
        client.write_all(&content).unwrap();
        path
    });
    let tested = server.test(S3_SECRET, &context()).unwrap();
    assert_eq!((tested.left, tested.unreachable), (None, None));
    assert_eq!(answers.join().unwrap(), "/7/pickpic-test.txt");
}

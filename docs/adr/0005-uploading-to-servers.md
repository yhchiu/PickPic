# 5. Speak SFTP with russh, and FTP and S3 with code of our own

Uploads go to servers over SFTP, FTP with and without TLS, and the protocol of
S3. They have to work on Windows 7, where the usual choices do not: OpenSSL
needs a separate build, libssh2 with the cryptography of Windows 7 cannot use
Ed25519 keys, and aws-lc aborts for want of `ProcessPrng`.

- **SFTP** uses `russh` and `russh-sftp`, written in Rust, with `ring` as the
  source of ciphers, which rustls uses already. They are asynchronous, so every
  upload runs a small tokio runtime on its own thread. Nothing else sees it.
- **FTP** is a module of about 300 lines. Uploading takes a dozen commands, and
  this way certificates, timeouts and the reuse of TLS sessions, which common
  servers insist on, are under our control.
- **S3** is one signed `PUT` through `ureq`. The official library would add
  more than a hundred crates for it.

A server proves who it is by the fingerprint of its host key, or of a
certificate that no known authority has signed. The user confirms it once.
Afterwards another one is refused, and never accepted by the way.

Passwords are kept by the system, bound to protocol, user, host and port:
DPAPI on Windows, the Secret Service on Linux. Where there is none they stay in
memory until the program ends. They are never written to the settings, not even
hidden, since that would only look safe.

## Consequences

- `russh` and `tokio` add about 4 MB to the program.
- `mio`, below tokio, calls two undocumented functions of `ntdll.dll`. Both are
  older than Windows 7, but only a real machine proves that they work together.
- `russh` depends on a crate for Pageant that brings `windows` along, and with it
  an import of `combase.dll`. Windows 7 has no such file and would refuse to
  start the program. `crates/pageant` takes its place through `[patch]`; it has
  to follow if `russh` ever asks for another version.
- `tools/test-servers.sh` sends files to OpenSSH, vsftpd and an S3 gateway. The
  images for Linux and Windows have an old and a new version of the first two.

//! Storage with the protocol of Amazon S3, which many other services speak.

use super::{encode, Place, Problem, Remote, Server};
use crate::i18n::t;
use crate::upload::{agent, run, Source};
use anyhow::{anyhow, bail, ensure, Result};
use chrono::{DateTime, Utc};
use ring::{digest, hmac};
use std::io::Read;

pub struct S3 {
    /// Scheme, host and perhaps a path.
    base: String,
    bucket: String,
    path_style: bool,
    public: bool,
    signer: Signer,
}

struct Signer {
    id: String,
    secret: String,
    region: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256(data: &mut dyn Read) -> std::io::Result<String> {
    let (mut state, mut buffer) = (digest::Context::new(&digest::SHA256), vec![0; 1 << 16]);
    loop {
        match data.read(&mut buffer)? {
            0 => return Ok(hex(state.finish().as_ref())),
            n => state.update(&buffer[..n]),
        }
    }
}

impl Signer {
    /// The value of the header "Authorization", version 4. The headers have to be
    /// in lower case and in order.
    fn sign(&self, method: &str, path: &str, headers: &[(&str, String)], payload: &str, time: DateTime<Utc>) -> String {
        let names = headers.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(";");
        let lines: String = headers.iter().map(|(name, value)| format!("{name}:{}\n", value.trim())).collect();
        let request = format!("{method}\n{path}\n\n{lines}\n{names}\n{payload}");
        let day = time.format("%Y%m%d").to_string();
        let scope = format!("{day}/{}/s3/aws4_request", self.region);
        let hash = hex(digest::digest(&digest::SHA256, request.as_bytes()).as_ref());
        let text = format!("AWS4-HMAC-SHA256\n{}\n{scope}\n{hash}", time.format("%Y%m%dT%H%M%SZ"));

        let mac = |key: &[u8], text: &str| hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), text.as_bytes());
        let mut key = mac(format!("AWS4{}", self.secret).as_bytes(), &day);
        for part in [self.region.as_str(), "s3", "aws4_request"] {
            key = mac(key.as_ref(), part);
        }
        let signature = hex(mac(key.as_ref(), &text).as_ref());
        format!("AWS4-HMAC-SHA256 Credential={}/{scope},SignedHeaders={names},Signature={signature}", self.id)
    }
}

impl S3 {
    pub fn new(server: &Server, secret: &str) -> Result<Self> {
        let region = Some(server.region.trim()).filter(|r| !r.is_empty()).unwrap_or("us-east-1").to_owned();
        let bucket = server.bucket.trim().to_owned();
        ensure!(!bucket.is_empty(), t("the bucket is missing", "沒有填寫儲存貯體"));
        ensure!(!bucket.contains(['/', '?', '#']), t("the name of the bucket is not valid", "儲存貯體的名稱不正確"));
        let mut base = server.host.trim().trim_end_matches('/').to_owned();
        if base.is_empty() {
            base = format!("s3.{region}.amazonaws.com");
        }
        if !base.contains("://") {
            base = format!("https://{base}");
        }
        ensure!(crate::upload::is_http(&base), t("the address of the service is not valid", "服務網址不正確"));
        Ok(Self {
            base,
            bucket,
            path_style: server.path_style,
            public: server.public,
            signer: Signer { id: server.user.trim().to_owned(), secret: secret.to_owned(), region },
        })
    }

    /// Host and path of an object, as they are signed.
    fn locate(&self, place: &Place) -> (String, String, String) {
        let (scheme, rest) = self.base.split_once("://").expect("the scheme was added");
        let (host, prefix) = rest.split_once('/').map_or((rest, String::new()), |(h, p)| (h, format!("/{p}")));
        // The usual port is not part of the header "Host".
        let port = if scheme.eq_ignore_ascii_case("https") { ":443" } else { ":80" };
        let host = host.strip_suffix(port).unwrap_or(host);
        let key = place.folders.iter().chain([&place.name]).map(|part| encode(part)).collect::<Vec<_>>().join("/");
        let (host, path) = if self.path_style {
            (host.to_owned(), format!("{prefix}/{}/{key}", encode(&self.bucket)))
        } else {
            (format!("{}.{host}", self.bucket), format!("{prefix}/{key}"))
        };
        (format!("{scheme}://{host}{path}"), host, path)
    }

    /// Without a source, the object is removed.
    fn request(&self, place: &Place, mut source: Option<&mut Source>) -> Result<String> {
        let (url, host, path) = self.locate(place);
        let hash = match &mut source {
            Some(source) => sha256(&mut source.preview()?)?,
            None => sha256(&mut std::io::empty())?,
        };
        let time = Utc::now();
        let mime = crate::output::mime_of(std::path::Path::new(&place.name));
        let mut headers = vec![("host", host.clone())];
        if source.is_some() {
            headers.insert(0, ("content-type", mime.to_owned()));
            if self.public {
                headers.push(("x-amz-acl", "public-read".into()));
            }
        }
        headers.push(("x-amz-content-sha256", hash.clone()));
        headers.push(("x-amz-date", time.format("%Y%m%dT%H%M%SZ").to_string()));
        let method = if source.is_some() { "PUT" } else { "DELETE" };
        let signature = self.signer.sign(method, &path, &headers, &hash, time);

        let mut request = ureq::http::Request::builder().method(method).uri(&url).header("User-Agent", "PickPic");
        for (name, value) in headers.iter().filter(|(name, _)| *name != "host") {
            request = request.header(*name, value);
        }
        request = request.header("Authorization", signature);
        let mut reply = match source {
            Some(source) => {
                let (request, progress) = (request.header("Content-Length", source.size), source.progress());
                run(request.body(ureq::SendBody::from_reader(&mut source.reader()?))?, &host, &progress)?
            }
            None => agent().run(request.body(())?).map_err(|e| anyhow!("{host}: {e}"))?,
        };
        if reply.status().is_success() {
            return Ok(url);
        }
        let status = reply.status().as_u16();
        let text = reply.body_mut().with_config().limit(1 << 16).lossy_utf8(true).read_to_string().unwrap_or_default();
        let part = |name: &str| {
            let (_, rest) = text.split_once(&format!("<{name}>"))?;
            Some(rest.split_once('<')?.0.replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
        };
        match part("Code") {
            Some(code) if code == "SignatureDoesNotMatch" => bail!(Problem::Password { refused: true }),
            Some(code) => bail!("{code}: {}", part("Message").unwrap_or_default()),
            None => bail!("{host}: HTTP {status}"),
        }
    }
}

impl Remote for S3 {
    fn send(&mut self, place: &Place, source: &mut Source) -> Result<String> {
        self.request(place, Some(source))
    }

    fn remove(&mut self, place: &Place) -> Result<()> {
        self.request(place, None).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::context, Protocol};
    use super::*;
    use chrono::TimeZone;

    /// Examples from "Signature Calculations for the Authorization Header" in the
    /// documentation of Amazon.
    #[test]
    fn signatures_match_the_documented_ones() {
        let signer = Signer {
            id: "AKIAIOSFODNN7EXAMPLE".into(),
            secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            region: "us-east-1".into(),
        };
        let time = Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap();
        let date = ("x-amz-date", "20130524T000000Z".to_owned());
        let host = ("host", "examplebucket.s3.amazonaws.com".to_owned());

        let hash = sha256(&mut std::io::empty()).unwrap();
        let range = ("range", "bytes=0-9".to_owned());
        let headers = [host.clone(), range, ("x-amz-content-sha256", hash.clone()), date.clone()];
        let get = signer.sign("GET", "/test.txt", &headers, &hash, time);
        assert!(get.ends_with("=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"), "{get}");

        let hash = sha256(&mut "Welcome to Amazon S3.".as_bytes()).unwrap();
        let headers = [
            ("date", "Fri, 24 May 2013 00:00:00 GMT".to_owned()),
            host,
            ("x-amz-content-sha256", hash.clone()),
            date,
            ("x-amz-storage-class", "REDUCED_REDUNDANCY".to_owned()),
        ];
        let put = signer.sign("PUT", "/test%24file.text", &headers, &hash, time);
        assert!(put.ends_with("=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"), "{put}");
    }

    #[test]
    fn buckets_are_part_of_the_path_or_the_host() {
        let mut server = Server {
            protocol: Protocol::S3,
            user: "id".into(),
            region: "ap-east-2".into(),
            bucket: "shots".into(),
            folder: "a b".into(),
            ..Server::default()
        };
        let locate = |server: &Server| {
            let place = server.place("圖.png", &context()).unwrap();
            S3::new(server, "").map(|s3| s3.locate(&place).0)
        };
        let key = "a%20b/%E5%9C%96.png";
        assert_eq!(locate(&server).unwrap(), format!("https://s3.ap-east-2.amazonaws.com/shots/{key}"));
        server.path_style = false;
        assert_eq!(locate(&server).unwrap(), format!("https://shots.s3.ap-east-2.amazonaws.com/{key}"));
        server.host = "http://storage.example:80/s3/".into();
        assert_eq!(locate(&server).unwrap(), format!("http://shots.storage.example/s3/{key}"));
        server.path_style = true;
        assert_eq!(locate(&server).unwrap(), format!("http://storage.example/s3/shots/{key}"));
        server.bucket = "a/b".into();
        assert!(locate(&server).is_err());
    }
}

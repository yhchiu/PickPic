#!/bin/bash
# Runs the tests that need a keyring or servers, which it starts in the image for
# Linux. Usage: test-servers.sh [names of tests]
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${1:-}" != --inside ]; then
    mkdir -p target/linux "${CARGO_HOME:-$HOME/.cargo}/registry"
    exec docker run --rm --init -v "$PWD:/work" -v "${CARGO_HOME:-$HOME/.cargo}/registry:/opt/cargo/registry" \
        -e CARGO_TARGET_DIR=target/linux \
        --add-host s3.test:127.0.0.1 --add-host shots.s3.test:127.0.0.1 pickpic-linux dbus-run-session -- tools/test-servers.sh --inside "$@"
fi
shift
export HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)

# Its password is given here, so nobody has to be asked.
mkdir -p "$HOME/.local/share/keyrings"
printf 'secret' | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1

mkdir -p /srv/s3/shots
versitygw --quiet --access tester --secret 'top/secret+key' --port 127.0.0.1:7070 --virtual-domain s3.test \
    posix /srv/s3 > /dev/null &

useradd --create-home --shell /bin/bash tester
echo 'tester:correct horse' | chpasswd
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=files.example -keyout /srv/key.pem -out /srv/cert.pem 2> /dev/null
mkdir -p /var/run/vsftpd/empty
# As strict as it gets: nothing without encryption, and data only from the same
# session. The last one is for programs that know no encryption.
ftp_server() { # ftp_server PORT [OPTION=VALUE...]
    printf '%s\n' listen=YES listen_address=127.0.0.1 "listen_port=$1" background=NO local_enable=YES write_enable=YES \
        anonymous_enable=NO pam_service_name=vsftpd secure_chroot_dir=/var/run/vsftpd/empty seccomp_sandbox=NO \
        rsa_cert_file=/srv/cert.pem rsa_private_key_file=/srv/key.pem "${@:2}" > "/srv/ftp-$1.conf"
    vsftpd "/srv/ftp-$1.conf" &
}
strict=(ssl_enable=YES force_local_logins_ssl=YES force_local_data_ssl=YES require_ssl_reuse=YES strict_ssl_read_eof=YES)
ftp_server 2121 "${strict[@]}"
ftp_server 2990 "${strict[@]}" implicit_ssl=YES
ftp_server 2122

# Two for SSH: one that takes passwords and keys, and one that only asks questions,
# as PAM makes it do on some systems.
mkdir -p /run/sshd ~tester/.ssh
ssh-keygen -q -t ed25519 -N '' -f /srv/key-open
ssh-keygen -q -t rsa -b 2048 -N 'my phrase' -f /srv/key-locked
ssh-keygen -q -t ecdsa -N '' -f /srv/key-unknown
cat /srv/key-open.pub /srv/key-locked.pub > ~tester/.ssh/authorized_keys
chown -R tester ~tester/.ssh
/usr/sbin/sshd -p 2222 -o UsePAM=no -o PasswordAuthentication=yes
/usr/sbin/sshd -p 2223 -o UsePAM=yes -o PasswordAuthentication=no -o ChallengeResponseAuthentication=yes
eval "$(ssh-agent)" > /dev/null
ssh-add -q /srv/key-unknown /srv/key-open

cargo test --locked -p pickpic-core -p pickpic-platform "$@" -- --ignored

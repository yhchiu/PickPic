# Starts servers for tests, inside one of the images. To be sourced. They know the
# user "tester" with the password "correct horse":
#   2222 SSH                              2121 FTP that insists on encryption
#   2223 SSH that only asks questions,    2990 the same, encrypted from the start
#        as PAM makes it do               2123 the same as 2121, but slow
#                                         2122 FTP that knows no encryption
#   7070 storage like S3 with the bucket "shots" and the secret "top/secret+key"
# servers=slow starts only the slow one, and servers=others only the others, so that
# two tests can run side by side. The first has a user "watcher" with the same password.
add_user() { # Only one at a time can be added.
    flock /srv sh -c 'useradd --create-home --shell /bin/bash "$0" && echo "$0:correct horse" | chpasswd' "$1"
}
certificate() { # certificate NAME
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=files.example -keyout "/srv/$1-key.pem" \
        -out "/srv/$1.pem" 2> /dev/null
}
mkdir -p /var/run/vsftpd/empty
ftp_server() { # ftp_server PORT CERTIFICATE [OPTION=VALUE...]
    printf '%s\n' listen=YES listen_address=127.0.0.1 "listen_port=$1" background=NO local_enable=YES write_enable=YES \
        anonymous_enable=NO pam_service_name=vsftpd secure_chroot_dir=/var/run/vsftpd/empty seccomp_sandbox=NO \
        rsa_cert_file="/srv/$2.pem" rsa_private_key_file="/srv/$2-key.pem" "${@:3}" > "/srv/ftp-$1.conf"
    vsftpd "/srv/ftp-$1.conf" &
}
# As strict as it gets: data only from the session that has logged in.
strict=(ssl_enable=YES force_local_logins_ssl=YES force_local_data_ssl=YES require_ssl_reuse=YES strict_ssl_read_eof=YES)
if [ "${servers:-slow}" = slow ]; then
    add_user watcher
    certificate slow
    ftp_server 2123 slow "${strict[@]}" local_max_rate=1000000
fi
[ "${servers:-others}" = others ] || return 0

add_user tester
certificate cert
ftp_server 2121 cert "${strict[@]}"
ftp_server 2990 cert "${strict[@]}" implicit_ssl=YES
ftp_server 2122 cert

mkdir -p /srv/s3/shots
versitygw --quiet --access tester --secret 'top/secret+key' --port 127.0.0.1:7070 --virtual-domain s3.test \
    posix /srv/s3 > /dev/null &

# The second key is protected by "my phrase"; the third may not log in.
mkdir -p /run/sshd ~tester/.ssh
ssh-keygen -q -t ed25519 -N '' -f /srv/key-open
ssh-keygen -q -t rsa -b 2048 -N 'my phrase' -f /srv/key-locked
ssh-keygen -q -t ecdsa -N '' -f /srv/key-unknown
cat /srv/key-open.pub /srv/key-locked.pub > ~tester/.ssh/authorized_keys
chown -R tester ~tester/.ssh
/usr/sbin/sshd -p 2222 -o UsePAM=no -o PasswordAuthentication=yes
/usr/sbin/sshd -p 2223 -o UsePAM=yes -o PasswordAuthentication=no -o ChallengeResponseAuthentication=yes

# The first process of the container. It replaces the start of the image, which would keep the host keys that
# were made with the image: everybody who has the image has those too.
# A dollar sign never stands before a bracket here, because the provider's Kubernetes would put a value there.
set -eu
umask 077
rm -f /etc/ssh/ssh_host_*
printf '%s' "$ANYRIG_HOST_KEY" | base64 -d > /etc/ssh/ssh_host_ed25519_key
ssh-keygen -y -f /etc/ssh/ssh_host_ed25519_key > /etc/ssh/ssh_host_ed25519_key.pub
mkdir -p /root/.ssh /run/sshd /etc/ssh/sshd_config.d
printf '%s\n' "$ANYRIG_LOGIN_KEY" > /root/.ssh/authorized_keys
unset ANYRIG_HOST_KEY ANYRIG_LOGIN_KEY
cat > /etc/ssh/sshd_config.d/00-anyrig.conf <<'END'
HostKey /etc/ssh/ssh_host_ed25519_key
AuthorizedKeysFile .ssh/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin prohibit-password
PidFile /run/sshd.pid
END
# Without these settings in force nobody may come in, and the container ends instead.
/usr/sbin/sshd -T | grep -qix 'passwordauthentication no'
/usr/sbin/sshd -T | grep -qix 'hostkey /etc/ssh/ssh_host_ed25519_key'
umask 022
exec tini -- /usr/sbin/sshd -D -e

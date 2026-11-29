#!/bin/sh
# Publica a atualização do cliente na VPS (docs/LAUNCHER.md).
#
#   tools/publish_client_update.sh <saída do client-update> <host ssh> [pasta remota]
#
# Envia primeiro os objetos novos (o nome é o hash: um objeto que já está lá nunca muda) e só
# depois o manifest. O rsync grava o manifest num temporário e o renomeia, então um launcher que
# baixe no meio da publicação vê o manifest antigo ou o novo inteiro, e os objetos dos dois
# existem. O rsync remoto roda como o usuário derust (dono de /srv/derust), com sudo.
set -eu

if [ $# -lt 2 ]; then
	echo "uso: $0 <saída do client-update> <host ssh> [pasta remota]" >&2
	exit 2
fi
out=$1
host=$2
remote=${3:-/srv/derust/update}

if [ ! -f "$out/manifest.txt" ] || [ ! -d "$out/objects" ]; then
	echo "$out não parece uma saída do client-update (falta manifest.txt ou objects/)" >&2
	exit 2
fi

rs="sudo -n -u derust rsync"
rsync -a --mkpath --ignore-existing --chmod=D755,F644 --info=stats1 --rsync-path="$rs" \
	"$out/objects/" "$host:$remote/objects/"
rsync -a --mkpath --chmod=F644 --rsync-path="$rs" "$out/manifest.txt" "$host:$remote/manifest.txt"
echo "publicado: $(sed -n 's/^version //p' "$out/manifest.txt") em $host:$remote"

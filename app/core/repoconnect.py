"""Connect KopiaLens to a kopia repository - every storage type kopia supports.

One flow for all of them: KopiaLens writes a config file (kopia's own folder or ``<data>/configs/``,
see ``config_location``) and runs ``kopia repository connect <provider> <flags>``. The repository
password travels in ``KOPIA_PASSWORD`` and storage secrets in kopia's own environment variables or
stdin (never argv, which is visible in a process list); kopia then persists the password
itself (Credential Manager on Windows, ``<config>.kopia-password`` elsewhere) - KopiaLens never
stores a repo password.

An EXISTING connection (KopiaUI's ``repository-*.config``, the CLI default, a config somebody
copied here) is ATTACHED, not copied: kopia's OS-keyring entry is keyed by the config's full path
(``internal/passwordpersist``), so a copy would silently lose the remembered password.

The field specs mirror kopia's own CLI flags (``cli/storage_*.go``) because the CLI is what we
drive. The screens render their forms from the same specs, so a new field is added in one place.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time

import config

from . import audit, kopiabin, repos
from .applog import get_logger
from .kopia import MISSING_KOPIA
from . import atomicfile

log = get_logger("repoconnect")

_CONNECT_LOCK = threading.Lock()   # id allocation + record insert must not interleave


def kopia_config_dir() -> str:
    """Where kopia itself keeps config files (``kopia --config-file`` with a bare name and
    KopiaUI's per-connection files both live here)."""
    if config.DEMO_INSTANCE:
        from .demoreplies import DISPLAY_CONFIG
        return os.path.dirname(DISPLAY_CONFIG)
    if os.name == "nt":
        base = os.environ.get("APPDATA") or os.path.join(os.path.expanduser("~"), "AppData", "Roaming")
        return os.path.join(base, "kopia")
    if sys.platform == "darwin":
        return os.path.join(os.path.expanduser("~"), "Library", "Application Support", "kopia")
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
    return os.path.join(base, "kopia")


# Where a KopiaLens-CREATED connection keeps its kopia config file: "data" by default; the
# connect form can also pick "kopia" or "folder" (any folder) per repository.
CONFIG_LOCATIONS = ("kopia", "data")
FORM_LOCATIONS = ("data", "kopia", "folder")


def _location_setting() -> str:
    try:
        from ..settings import load_settings
        return str(load_settings().get("kopialens", {}).get("kopia_config_location") or "").strip()
    except Exception:  # noqa: BLE001 - a settings read must not break a connect
        return ""


def config_location() -> str:
    """The default place for a new connection's config file: `data` = KopiaLens's data folder,
    used by this copy only (the default everywhere); `kopia` = kopia's own config folder, so
    KopiaUI and the kopia command line see the connection too. Env beats the setting."""
    env = (os.environ.get("KOPIALENS_KOPIA_CONFIG_LOCATION") or "").strip().lower()
    if env in CONFIG_LOCATIONS:
        return env
    chosen = _location_setting().lower()
    return chosen if chosen in CONFIG_LOCATIONS else "data"


def _copy_tag() -> str:
    """Six hex characters unique to this copy's data folder, so two copies never pick one name."""
    return hashlib.sha256(os.path.normcase(os.path.abspath(config.DATA_DIR)).encode("utf-8")).hexdigest()[:6]


def managed_config_path(rid: str, location: str = "", folder: str = "") -> str:
    """A free path for the config file of a connection KopiaLens creates. `location` is
    data/kopia/folder (empty = `config_location()`); `folder` is the folder for "folder".
    Outside our data folder the name carries `_copy_tag()` and KopiaUI's `repository-*.config`
    shape. Never an existing file: a taken name gets -2, -3, ..."""
    loc = (location or config_location()).strip().lower()
    if loc not in FORM_LOCATIONS:
        raise ValueError(f"Unknown place for the connection file: {location}")
    if loc == "data":
        base, stem = os.path.join(config.DATA_DIR, "configs"), f"repo{rid}"
    else:
        if loc == "kopia":
            base = kopia_config_dir()
        else:
            base = os.path.expanduser((folder or "").strip())
            if not base or not os.path.isabs(base):
                raise ValueError("Enter the full path of the folder for the connection file.")
            if os.path.exists(base) and not os.path.isdir(base):
                raise ValueError(f"{base} is a file, not a folder.")
        stem = f"repository-kopialens-{_copy_tag()}-{rid}"
    path, n = os.path.join(base, stem + ".config"), 2
    while _config_siblings(path):
        path, n = os.path.join(base, f"{stem}-{n}.config"), n + 1
    return path


def is_managed_config(config_file: str | None) -> bool:
    """True when this path is a config KopiaLens created (either location). Used to decide whether
    removing a repo may delete the file - a user's own config is never deleted."""
    if not config_file:
        return False
    try:
        path = os.path.abspath(config_file)
        name = os.path.basename(path)
        in_kopia = os.path.normcase(os.path.dirname(path)) == os.path.normcase(
            os.path.abspath(kopia_config_dir()))
        in_data = os.path.normcase(os.path.dirname(path)) == os.path.normcase(
            os.path.abspath(os.path.join(config.DATA_DIR, "configs")))
        if re.match(rf"^repository-kopialens-{_copy_tag()}-\d{{1,12}}(-\d+)?\.config$", name):
            return True                     # this copy's own name, in any folder
        if not (in_kopia or in_data):
            return False
        return bool(re.match(r"^(repo\d{1,12}(-\d+)?\.config|repository-kopialens-\d{1,12}\.config)$", name))
    except Exception:  # noqa: BLE001
        return False


def _field(key: str, flag: str, label: str, kind: str = "text", *, required: bool = False,
           secret: bool = False, default=None, help: str = "", advanced: bool = False,
           env: str = "") -> dict:
    # `env`: kopia reads this secret from that environment variable (cli/storage_*.go `.Envar`),
    # so it never has to appear in argv.
    return {"key": key, "flag": flag, "label": label, "kind": kind, "required": required,
            "secret": secret, "default": default, "help": help, "advanced": advanced, "env": env}


def _bool(key: str, flag: str, label: str, *, default: bool = False, help: str = "",
          advanced: bool = False) -> dict:
    f = _field(key, flag, label, "bool", default=default, help=help, advanced=advanced)
    # kingpin answers --no-<flag> for a bool whose default is true; a False value must send that
    # form or the flag keeps its default instead of the user's choice.
    f["negate"] = f"--no-{flag.lstrip('-')}"
    return f


PROVIDERS: dict[str, dict] = {
    "filesystem": {
        "label": "Local folder or NAS",
        "provider": "filesystem",
        "summary": "A folder on this machine, a mounted drive, or a mapped network share.",
        "cloud": False,
        "fields": [
            _field("path", "--path", "Folder", "path", required=True,
                   help="The folder that holds the repository."),
            _bool("flat", "--flat", "Flat layout", advanced=True),
            _field("owner_uid", "--owner-uid", "Owner UID", advanced=True),
            _field("owner_gid", "--owner-gid", "Owner GID", advanced=True),
            _field("file_mode", "--file-mode", "File mode", advanced=True),
            _field("dir_mode", "--dir-mode", "Folder mode", advanced=True),
        ],
    },
    "sftp": {
        "label": "SFTP server",
        "provider": "sftp",
        "summary": "A repository on any SSH/SFTP server.",
        "cloud": False,
        "requires_any": [("[sftp_password]", "[keyfile]", "[key_data]"),
                         ("[known_hosts]", "[known_hosts_data]")],
        # kopia skips both groups when the system ssh command is used (cli/storage_sftp.go)
        "requires_any_unless": "external",
        "fields": [
            _field("host", "--host", "Server", required=True),
            _field("port", "--port", "Port", "int", default=22),
            _field("username", "--username", "User name", required=True),
            _field("path", "--path", "Folder on the server", required=True),
            _field("sftp_password", "--sftp-password", "Password", "password", secret=True),
            _field("keyfile", "--keyfile", "Private key file", "file", advanced=True),
            _field("key_data", "--key-data", "Private key data", "text", secret=True, advanced=True),
            _field("known_hosts", "--known-hosts", "Known hosts file", "file", advanced=True),
            _field("known_hosts_data", "--known-hosts-data", "Known hosts entries", "lines", advanced=True),
            _bool("embed_credentials", "--embed-credentials", "Embed key and known hosts in the config",
                  advanced=True),
            _bool("external", "--external", "Use the system SSH command", advanced=True,
                  help="Reuse your existing SSH setup (ssh-agent, config) instead of a key or password."),
            _field("ssh_command", "--ssh-command", "SSH command", default="ssh", advanced=True),
            _field("ssh_args", "--ssh-args", "SSH arguments", advanced=True),
            _bool("flat", "--flat", "Flat layout", advanced=True),
        ],
    },
    "s3": {
        "label": "Amazon S3 or compatible",
        "provider": "s3",
        "summary": "Amazon S3, MinIO, Cloudflare R2, Wasabi, Backblaze B2's S3 API and others.",
        "cloud": True,
        "requires_any": [("[access_key]", "[secret_access_key]")],
        "fields": [
            _field("bucket", "--bucket", "Bucket", required=True),
            _field("endpoint", "--endpoint", "Endpoint", default="s3.amazonaws.com",
                   help="Change this for anything that is not Amazon S3."),
            _field("region", "--region", "Region"),
            _field("access_key", "--access-key", "Access key ID", required=True),
            _field("secret_access_key", "--secret-access-key", "Secret access key", "password",
                   required=True, secret=True, env="AWS_SECRET_ACCESS_KEY"),
            _field("session_token", "--session-token", "Session token", "password", secret=True,
                   advanced=True, env="AWS_SESSION_TOKEN"),
            _field("prefix", "--prefix", "Prefix",
                   help="Folder inside the bucket. End it with a slash to use it as a directory."),
            _bool("disable_tls", "--disable-tls", "Use plain HTTP", advanced=True),
            _bool("disable_tls_verification", "--disable-tls-verification",
                  "Skip the TLS certificate check", advanced=True),
            _field("root_ca_pem_path", "--root-ca-pem-path", "Certificate authority file", "file",
                   advanced=True),
        ],
    },
    "b2": {
        "label": "Backblaze B2",
        "provider": "b2",
        "summary": "A Backblaze B2 bucket (application key ID and key).",
        "cloud": True,
        "fields": [
            _field("bucket", "--bucket", "Bucket", required=True),
            _field("key_id", "--key-id", "Key ID", required=True),
            _field("key", "--key", "Application key", "password", required=True, secret=True,
                   env="B2_KEY"),
            _field("prefix", "--prefix", "Prefix"),
        ],
    },
    "gcs": {
        "label": "Google Cloud Storage",
        "provider": "gcs",
        "summary": "A Google Cloud Storage bucket.",
        "cloud": True,
        "fields": [
            _field("bucket", "--bucket", "Bucket", required=True),
            _field("prefix", "--prefix", "Prefix"),
            _field("credentials_file", "--credentials-file", "Service account JSON", "file",
                   advanced=True,
                   help="Leave empty to use the machine's application default credentials."),
            _bool("embed_credentials", "--embed-credentials", "Embed the credentials in the config",
                  advanced=True),
            _bool("read_only", "--read-only", "Connect read-only", advanced=True),
        ],
    },
    "azure": {
        "label": "Azure Blob Storage",
        "provider": "azure",
        "storage_type": "azureBlob",
        "summary": "An Azure storage account container, with a key, a SAS token, or a service principal.",
        "cloud": True,
        "requires_any": [("[storage_key]", "[sas_token]", "[tenant_id]")],
        "fields": [
            _field("container", "--container", "Container", required=True),
            _field("storage_account", "--storage-account", "Storage account", required=True),
            _field("storage_key", "--storage-key", "Account key", "password", secret=True,
                   env="AZURE_STORAGE_KEY"),
            _field("sas_token", "--sas-token", "SAS token", "password", secret=True,
                   env="AZURE_STORAGE_SAS_TOKEN"),
            _field("storage_domain", "--storage-domain", "Storage domain", advanced=True),
            _field("prefix", "--prefix", "Prefix"),
            _field("tenant_id", "--tenant-id", "Service principal tenant ID", advanced=True),
            _field("client_id", "--client-id", "Service principal client ID", advanced=True),
            _field("client_secret", "--client-secret", "Service principal secret", "password",
                   secret=True, advanced=True, env="AZURE_CLIENT_SECRET"),
            _field("client_cert", "--client-cert", "Service principal certificate", "file",
                   advanced=True),
            _field("azure_federated_token_file", "--azure-federated-token-file",
                   "Federated token file", "file", advanced=True),
        ],
    },
    "webdav": {
        "label": "WebDAV server",
        "provider": "webdav",
        "summary": "Any WebDAV server (Nextcloud, ownCloud, a NAS, ...).",
        "cloud": False,
        "fields": [
            _field("url", "--url", "URL", required=True),
            _field("webdav_username", "--webdav-username", "User name"),
            _field("webdav_password", "--webdav-password", "Password", "password", secret=True,
                   env="KOPIA_WEBDAV_PASSWORD"),
            _bool("atomic_writes", "--atomic-writes", "Provider supports atomic writes", advanced=True),
            _bool("flat", "--flat", "Flat layout", advanced=True),
        ],
    },
    "rclone": {
        "label": "Rclone remote",
        "provider": "rclone",
        "summary": "Anything rclone can reach (Google Drive, OneDrive, Dropbox, ...).",
        "cloud": True,
        "fields": [
            _field("remote_path", "--remote-path", "Remote path", required=True,
                   help="An rclone remote and path, for example 'mydrive:kopia'."),
            _field("rclone_exe", "--rclone-exe", "rclone program", "file", advanced=True),
            _field("rclone_args", "--rclone-args", "Extra rclone arguments", advanced=True),
            _field("embed_rclone_config", "--embed-rclone-config", "Embed the rclone config", "file",
                   advanced=True),
            _bool("atomic_writes", "--atomic-writes", "Provider supports atomic writes",
                  default=True, advanced=True),
        ],
    },
    "gdrive": {
        "label": "Google Drive",
        "provider": "gdrive",
        "summary": "A Google Drive folder, with a service account or application default credentials.",
        "cloud": True,
        "fields": [
            _field("folder_id", "--folder-id", "Folder ID", required=True,
                   help="The Drive folder's ID, from its share link."),
            _field("credentials_file", "--credentials-file", "Service account JSON", "file",
                   advanced=True),
            _bool("embed_credentials", "--embed-credentials", "Embed the credentials in the config",
                  advanced=True),
            _bool("read_only", "--read-only", "Connect read-only", advanced=True),
        ],
    },
    "server": {
        "label": "Kopia repository server",
        "provider": "server",
        "summary": "A repository another kopia server already has open (KopiaUI or a headless server).",
        "cloud": False,
        "can_create": False,
        "fields": [
            _field("url", "--url", "Server URL", required=True,
                   help="For example https://127.0.0.1:51515."),
            _field("server_cert_fingerprint", "--server-cert-fingerprint", "Certificate fingerprint",
                   advanced=True),
            _field("username", "--override-username", "Username", advanced=True,
                   help="The account's user name on the kopia server, when it isn't this computer's."),
            _field("hostname", "--override-hostname", "Hostname", advanced=True,
                   help="The host part of the account (user@host), when it isn't this computer's name."),
        ],
    },
    "token": {
        "label": "Repository token",
        "provider": "from-config",
        "summary": "A connection token made by `kopia repository status --json` "
                   "or `kopia repository connect --token`.",
        "cloud": False,
        "can_create": False,
        "password": False,   # the token carries the password itself
        "requires_any": [("[token]", "[token_file]")],
        "fields": [
            _field("token", "--token", "Token", "text", secret=True),
            _field("token_file", "--token-file", "Token file", "file"),
        ],
    },
}

# Connect as another user@host (KopiaUI's "Connect As"), e.g. to continue another computer's or
# BlinkDisk's snapshots. Every storage type takes it; a server connection has its own pair.
for _key, _prov in PROVIDERS.items():
    if _key not in ("server", "token"):
        _prov["fields"] += [
            _field("override_username", "--override-username", "Connect as user", advanced=True,
                   help="The user name snapshots are made as, when it isn't this computer's user."),
            _field("override_hostname", "--override-hostname", "Connect as computer", advanced=True,
                   help="The computer name snapshots are made as, when it isn't this computer's name."),
        ]
    # kopia's own read-only connection: kopia refuses every repository write through it.
    _prov["fields"].append(dict(
        _bool("kopia_readonly", "--readonly", "Read-only connection", advanced=True,
              help="kopia refuses every change through this connection. KopiaLens can browse, search, "
                   "index, mount and restore, but can't back up, delete or edit policies."),
        connect_only=True))


# One line under each field kopia's form leaves unexplained (from kopia's own flag help).
_FIELD_HELP = {
    "flat": "Keeps kopia's files in one folder instead of subfolders. Only for a repository made that way.",
    "owner_uid": "User ID that owns the files kopia writes.",
    "owner_gid": "Group ID that owns the files kopia writes.",
    "file_mode": "Permissions for new files, such as 0600 (kopia's default).",
    "dir_mode": "Permissions for new folders, such as 0700 (kopia's default).",
    "keyfile": "The private key file used to sign in to the server.",
    "key_data": "The private key itself, pasted in, instead of a file.",
    "known_hosts": "A known_hosts file listing the server's key, so kopia can check it's the right server.",
    "known_hosts_data": "The known_hosts lines themselves, pasted in, instead of a file.",
    "ssh_command": "The SSH program to run, when it isn't ssh.",
    "ssh_args": "Extra arguments for that SSH program.",
    "session_token": "Only for temporary AWS credentials.",
    "disable_tls": "For a server that only speaks plain HTTP, such as a local MinIO.",
    "disable_tls_verification": "Accepts the server's certificate without checking it. Only for a self-signed certificate.",
    "root_ca_pem_path": "A certificate authority file, for a server whose certificate this computer doesn't trust.",
    "read_only": "Asks the storage for read-only access, so nothing can be written.",
    "storage_domain": "Only for Azure clouds other than the public one.",
    "tenant_id": "For signing in with an Azure service principal instead of a storage key.",
    "client_id": "For signing in with an Azure service principal instead of a storage key.",
    "client_secret": "The service principal's secret.",
    "client_cert": "The service principal's certificate, instead of a secret.",
    "azure_federated_token_file": "A file holding an Azure federated token (workload identity).",
    "atomic_writes": "Tick when the server never shows half-written files. Leave it if unsure.",
    "rclone_exe": "Where the rclone program is, when it isn't on the path.",
    "rclone_args": "Extra arguments passed to rclone.",
    "embed_rclone_config": "An rclone config file to keep inside the connection file.",
    "server_cert_fingerprint": "The server certificate's SHA-256 fingerprint. Needed for a self-signed certificate.",
}
_EMBED_HELP = {"sftp": "Keeps the key and known hosts inside the connection file, so those files aren't needed later.",
               "gcs": "Keeps the service account JSON inside the connection file.",
               "gdrive": "Keeps the service account JSON inside the connection file."}
# Shown on Create instead of the field's own help.
_CREATE_HELP = {"path": "The folder where the repository will be created. An empty folder is best."}
# Example values shown inside empty advanced boxes.
_FIELD_HINT = {
    "owner_uid": "1000", "owner_gid": "1000", "file_mode": "0600", "dir_mode": "0700",
    "keyfile": "~/.ssh/id_ed25519", "key_data": "-----BEGIN OPENSSH PRIVATE KEY-----",
    "known_hosts": "~/.ssh/known_hosts", "known_hosts_data": "nas.example.com ssh-ed25519 AAAA...",
    "ssh_command": "ssh", "ssh_args": "-o Port=2222", "root_ca_pem_path": "ca.pem",
    "storage_domain": "blob.core.usgovcloudapi.net", "tenant_id": "00000000-0000-0000-0000-000000000000",
    "client_id": "00000000-0000-0000-0000-000000000000", "client_cert": "principal.pem",
    "azure_federated_token_file": "/var/run/secrets/azure/tokens/azure-identity-token",
    "rclone_exe": "rclone", "rclone_args": "--fast-list", "embed_rclone_config": "rclone.conf",
    "credentials_file": "service-account.json", "server_cert_fingerprint": "64 hexadecimal characters",
}
# Shown when the box is ticked. kopia saves a storage's folder layout in a `.shards` file at
# create time (repo/blob/sharded); only a storage without one takes, and saves, this setting.
_FIELD_WARN = {
    "flat": ("Not recommended. Tick this only if the repository was created with a flat layout. "
             "On any other repository it can make the backups unreadable.",
             "Not recommended. Every file kopia stores goes into one folder, which gets slow as "
             "backups grow. This can't be changed later."),
}
_IDENTITY_KEYS = {"override_username": "username", "override_hostname": "hostname",
                  "username": "username", "hostname": "hostname"}


def default_identity() -> dict:
    """The user and computer names kopia connects as when "Connect as" is left empty: a fixed
    identity from the environment, else kopia's own rule (repo/userhost.go: the user without its
    Windows domain; the host name up to the first dot, lowercased)."""
    import getpass
    import socket
    user = os.environ.get(_IDENTITY_ENV["override_username"], "").strip()
    host = os.environ.get(_IDENTITY_ENV["override_hostname"], "").strip()
    if not user:
        try:
            user = getpass.getuser()
        except Exception:  # noqa: BLE001
            user = ""
    if not host:
        host = socket.gethostname().split(".")[0].lower()
    return {"username": user, "hostname": host}

# `kopia repository create` format choices, kopia's default first (repo/hashing, repo/encryption,
# repo/splitter, repo/ecc; cli/command_repository_create.go). Fixed once the repository exists.
FORMAT_CHOICES = {
    "encryption": ["AES256-GCM-HMAC-SHA256", "CHACHA20-POLY1305-HMAC-SHA256"],
    "block_hash": ["BLAKE2B-256-128", "BLAKE2B-256", "BLAKE2S-128", "BLAKE2S-256", "BLAKE3-256",
                   "BLAKE3-256-128", "HMAC-SHA256", "HMAC-SHA256-128", "HMAC-SHA224", "HMAC-SHA3-224",
                   "HMAC-SHA3-256"],
    "object_splitter": ["DYNAMIC-4M-BUZHASH", "DYNAMIC-1M-BUZHASH", "DYNAMIC-2M-BUZHASH", "DYNAMIC-8M-BUZHASH",
                        "DYNAMIC-4M-RABINKARP", "FIXED-4M", "FIXED-1M", "FIXED-8M"],
    "ecc_overhead_percent": ["0", "1", "2", "5", "10"],
    "format_version": ["0", "2", "1"],
}


def provider_list() -> list[dict]:
    """The provider specs for the screens - one source with both flows."""
    out = []
    ident = default_identity()
    for key, spec in PROVIDERS.items():
        out.append({
            "key": key,
            "label": spec["label"],
            "summary": spec.get("summary", ""),
            "cloud": bool(spec.get("cloud")),
            "password": spec.get("password", True),
            # A repository server and a token are CONNECTIONS to an existing repository - neither
            # can create one, so the create screen must not offer them.
            "can_create": bool(spec.get("can_create", True)),
            # "fill at least one of these" groups, by field key, for the form
            "requires_any": [[g.strip("[]") for g in group] for group in spec.get("requires_any", [])],
            "requires_any_unless": spec.get("requires_any_unless", ""),
            "fields": [_with_help(key, f, ident) for f in spec["fields"]],
        })
    return out


def _with_help(provider: str, field: dict, ident: dict | None = None) -> dict:
    out = dict(field)
    if not out["help"]:
        out["help"] = (_EMBED_HELP.get(provider, "") if out["key"] == "embed_credentials"
                       else _FIELD_HELP.get(out["key"], ""))
    out["help_create"] = _CREATE_HELP.get(out["key"], "")
    out["placeholder"] = _FIELD_HINT.get(out["key"], "")
    out["warn"], out["warn_create"] = _FIELD_WARN.get(out["key"], ("", ""))
    if out["key"] == "kopia_readonly":
        out["advanced"] = False          # always in view: it decides what KopiaLens may do here
    # The identity kopia connects as: in view, with the name it uses when left empty as the hint.
    if out["key"] in _IDENTITY_KEYS and out["flag"].startswith("--override-"):
        out["advanced"] = False
        out["identity"] = _IDENTITY_KEYS[out["key"]]
        out["placeholder"] = (ident or {}).get(_IDENTITY_KEYS[out["key"]], "")
    return out


def _spec(provider: str) -> dict:
    spec = PROVIDERS.get(provider)
    if not spec:
        raise ValueError(f"unknown storage type: {provider!r}")
    return spec


def validate_fields(provider: str, fields: dict) -> list[str]:
    """Missing-required messages for a provider form. Returns [] when the form is complete."""
    spec = _spec(provider)
    missing = []
    for f in spec["fields"]:
        if not f["required"]:
            continue
        value = fields.get(f["key"])
        if f["kind"] == "bool":
            continue
        if value is None or str(value).strip() == "":
            missing.append(f"{f['label']} is required.")
    unless = spec.get("requires_any_unless")
    groups = [] if (unless and fields.get(unless)) else spec.get("requires_any", [])
    for group in groups:
        keys = [g.strip("[]") for g in group]
        if not any(str(fields.get(k) or "").strip() for k in keys):
            labels = " or ".join(next(f["label"] for f in spec["fields"] if f["key"] == k)
                                 for k in keys)
            missing.append(f"{labels} is required.")
    return missing + _input_mistakes(provider, fields)


def _input_mistakes(provider: str, fields: dict) -> list[str]:
    """Obvious typing mistakes kopia would answer with a cryptic error. Anything else is left to
    kopia, whose own message is shown."""
    out = []
    path = str(fields.get("path") or "").strip()
    if provider == "filesystem" and path and not re.match(r"^([A-Za-z]:[\\/]|[\\/]|~)", path):
        out.append("Enter the folder's full path, starting from the drive or /.")
    host = str(fields.get("host") or "").strip()
    if provider == "sftp" and host.count(":") == 1 and not host.startswith("["):
        out.append("Enter the port in the Port field, not after the server name.")
    endpoint = str(fields.get("endpoint") or "").strip().lower()
    if provider == "s3" and endpoint.startswith(("http://", "https://")):
        out.append("Enter the endpoint without http:// or https://. For plain HTTP, tick Use plain HTTP under Advanced options.")
    return out


# `kopia repository create` format options (cli/command_repository_create.go). They fix the
# repository's on-disk format and CANNOT be changed later, so they pass through only when the user
# asks; when absent kopia's own defaults apply (--block-hash/--encryption/--object-splitter etc.).
CREATE_OPTIONS = {
    "block_hash": "--block-hash",
    "encryption": "--encryption",
    "ecc": "--ecc",
    "ecc_overhead_percent": "--ecc-overhead-percent",
    "object_splitter": "--object-splitter",
    "format_version": "--format-version",
}


def build_connect_args(provider: str, fields: dict, config_file: str, password: str | None) -> list[str]:
    """The full argv for `kopia repository connect`. The repository password is NOT part of it
    (KOPIA_PASSWORD is set on the child instead - argv is visible in a process list)."""
    return _build_args("connect", provider, fields, config_file, None)


def build_create_args(provider: str, fields: dict, config_file: str, options: dict | None = None) -> list[str]:
    """The full argv for `kopia repository create` - the same storage flags plus the format
    options. kopia refuses a non-empty storage location itself."""
    return _build_args("create", provider, fields, config_file, options)


# A fixed identity where this machine's own name is not stable (the Home Assistant add-on's
# container): these fill an empty "Connect as" field, so every snapshot continues one history.
_IDENTITY_ENV = {"override_hostname": "KOPIALENS_KOPIA_HOSTNAME", "override_username": "KOPIALENS_KOPIA_USERNAME"}


def _build_args(verb: str, provider: str, fields: dict, config_file: str,
                options: dict | None) -> list[str]:
    spec = _spec(provider)
    if verb == "create" and not spec.get("can_create", True):
        raise ValueError(f"{spec['label']} cannot host a new repository - connect to one instead.")
    args = [kopiabin.exe(), "--config-file", config_file, "repository", verb, spec["provider"]]
    for f in spec["fields"]:
        if verb != "connect" and f.get("connect_only"):
            continue
        value = fields.get(f["key"])
        if f["key"] in _IDENTITY_ENV and (value is None or str(value).strip() == ""):
            value = os.environ.get(_IDENTITY_ENV[f["key"]], "").strip()
        if f["kind"] == "bool":
            if value is None:
                continue
            want = bool(value)
            if want != bool(f.get("default", False)):
                args.append(f["flag"] if want else f.get("negate") or f["flag"])
            continue
        if value is None or str(value).strip() == "":
            continue
        if f.get("env") or (provider == "token" and f["key"] == "token"):
            continue                 # carried by `secret_inputs`, never argv
        args += [f["flag"], str(value)]
    if provider == "token" and str(fields.get("token") or "").strip():
        args.append("--token-stdin")
    for key, flag in CREATE_OPTIONS.items():
        value = (options or {}).get(key)
        if value is None or str(value).strip() == "" or str(value).strip() == "0":
            continue
        if key in FORMAT_CHOICES and str(value) not in FORMAT_CHOICES[key]:
            raise ValueError(f"Unknown choice for {key}: {value}")
        args += [flag, str(value)]
    # kopia's own update check is not ours to run (it costs a network round trip and prints a
    # notice nobody sees here); KopiaLens checks for ITS updates separately.
    args.append("--no-check-for-updates")
    return args


def secret_inputs(provider: str, fields: dict) -> tuple[dict, str | None]:
    """``(env, stdin)`` for the secrets `_build_args` leaves out of argv: kopia's own environment
    variables, and the repository token over ``--token-stdin``."""
    spec = _spec(provider)
    env = {f["env"]: str(fields[f["key"]]) for f in spec["fields"]
           if f.get("env") and str(fields.get(f["key"]) or "").strip()}
    token = str(fields.get("token") or "").strip() if provider == "token" else ""
    return env, (token or None)


def _run(args: list[str], password: str | None, timeout: float = 600.0,
         extra_env: dict | None = None, stdin_text: str | None = None) -> dict:
    """Run one connect/attach command. Secrets go in the environment or stdin only; with no stdin
    text, stdin is DEVNULL so a password prompt fails instantly instead of hanging."""
    env = dict(os.environ)
    env["KOPIA_CHECK_FOR_UPDATES"] = "false"
    env.update(extra_env or {})
    if password:
        env["KOPIA_PASSWORD"] = password
    if not kopiabin.resolve():
        return {"returncode": 1, "stdout": "", "stderr": MISSING_KOPIA, "command": args}
    t0 = time.time()
    try:
        stdin_kw = {"input": stdin_text} if stdin_text is not None else {"stdin": subprocess.DEVNULL}
        res = subprocess.run(
            args, capture_output=True, text=True, encoding="utf-8", errors="replace",
            timeout=timeout, env=env, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            **stdin_kw,
        )
    except subprocess.TimeoutExpired:
        return {"returncode": -9, "stdout": "", "stderr": f"kopia timed out after {timeout:.0f}s",
                "command": args, "elapsed": time.time() - t0}
    except OSError as exc:
        return {"returncode": 1, "stdout": "", "stderr": f"{MISSING_KOPIA} ({exc})",
                "command": args, "elapsed": time.time() - t0}
    return {"returncode": res.returncode, "stdout": res.stdout or "", "stderr": res.stderr or "",
            "command": args, "elapsed": time.time() - t0}


_CONFIG_SUFFIXES = ("", ".kopia-password", ".update-info.json", ".mlock")


def _config_siblings(config_file: str) -> list[str]:
    """A config file and the siblings kopia keeps beside it that exist on disk."""
    return [config_file + s for s in _CONFIG_SUFFIXES if os.path.isfile(config_file + s)]


def _remove_config_files(config_file: str) -> None:
    """Remove a config file and the siblings kopia keeps beside it (persisted password, update
    info, lock). Used for what a FAILED connect left behind, and for a managed config the user
    asked to delete with the repo. Never called on a config KopiaLens did not create."""
    for suffix in _CONFIG_SUFFIXES:
        path = config_file + suffix
        try:
            if os.path.isfile(path):
                os.remove(path)
        except OSError:
            pass


def connect(provider: str, fields: dict, password: str, name: str = "", short_name: str = "",
            counts_as_backup: bool = True, allow_duplicate: bool = False,
            location: str = "", folder: str = "") -> dict:
    """Connect a repository KopiaLens manages the config for, and record it. `location`/`folder`:
    where the config file goes (`managed_config_path`)."""
    return _establish("connect", provider, fields, password, name, short_name, counts_as_backup,
                      allow_duplicate=allow_duplicate, location=location, folder=folder)


def create(provider: str, fields: dict, password: str, name: str = "", short_name: str = "",
           counts_as_backup: bool = True, options: dict | None = None,
           location: str = "", folder: str = "") -> dict:
    """Create a NEW repository in the given storage and record it (kopia's `repository create`
    initializes the storage and connects this config to it in one step).

    The storage location must be EMPTY - kopia refuses otherwise, and that refusal is surfaced
    as-is. This is the one flow that writes to a user's storage rather than only reading it."""
    return _establish("create", provider, fields, password, name, short_name, counts_as_backup,
                      options, location=location, folder=folder)


def unreadable_entries(path: str, budget: float = 2.0) -> int:
    """Linux/macOS, not root: how many items in the repository folder's top two levels this user
    can't read. Without this, kopia retries "permission denied" for minutes before failing.
    Time-boxed; 0 also when the folder is missing (kopia reports that itself). A folder this user
    can't open, or can't reach through a parent, counts as one."""
    if os.name == "nt" or os.geteuid() == 0:
        return 0
    try:
        os.stat(path)
    except PermissionError:
        return 1                      # a parent folder blocks the way
    except OSError:
        return 0
    if not os.path.isdir(path):
        return 0
    if not os.access(path, os.R_OK | os.X_OK):
        return 1
    deadline = time.time() + budget
    blocked = 0

    def check(entry: os.DirEntry) -> bool:
        nonlocal blocked
        is_dir = entry.is_dir(follow_symlinks=False)
        if not os.access(entry.path, os.R_OK | (os.X_OK if is_dir else 0)):
            blocked += 1
            return False
        return is_dir

    try:
        with os.scandir(path) as top:
            subdirs = [e.path for e in top if check(e)]
        for sub in subdirs:
            if time.time() > deadline:
                break
            with os.scandir(sub) as it:
                for e in it:
                    check(e)
    except OSError:
        pass
    return blocked


class DuplicateRepo(ValueError):
    """The connection points at a repository KopiaLens already has (it would be indexed twice)."""

    def __init__(self, repo: str, name: str):
        self.repo, self.name = repo, name
        super().__init__(f"This is the same repository as {name}.")


def same_repository(config_file: str, unique_id: str = "") -> dict | None:
    """The existing kopia record for the same repository, or None: by kopia's repository id when
    both sides know it (one repository reached two ways), else by storage location."""
    from . import coexist
    key = coexist.storage_key(coexist.read_config(config_file))
    if not key and not unique_id:
        return None
    default_cfg = os.path.join(kopia_config_dir(), "repository.config")
    for rec in repos.all_records():
        if rec.get("kind", "kopia") != "kopia" or rec.get("demo"):
            continue
        path = rec.get("config_file") or default_cfg
        if os.path.normcase(os.path.abspath(path)) == os.path.normcase(os.path.abspath(config_file)):
            continue
        if unique_id and rec.get("unique_id"):
            if rec["unique_id"] == unique_id:
                return rec
        elif key and coexist.storage_key(coexist.read_config(path)) == key:
            return rec
    return None


def _status_of(config_file: str | None) -> dict:
    """kopia's ``repository status --json`` for a connection file (None = kopia's default), or {}."""
    args = [kopiabin.exe()] + (["--config-file", config_file] if config_file else [])
    res = _run(args + ["repository", "status", "--json"], None, timeout=120.0)
    if res["returncode"] != 0:
        return {}
    try:
        data = json.loads(res["stdout"]) if (res["stdout"] or "").strip() else {}
    except ValueError:
        return {}
    return data if isinstance(data, dict) else {}


def _establish(verb: str, provider: str, fields: dict, password: str, name: str, short_name: str,
               counts_as_backup: bool, options: dict | None = None,
               allow_duplicate: bool = False, location: str = "", folder: str = "") -> dict:
    """The shared connect/create path: validate, allocate an id + managed config, run kopia, record.

    Raises ValueError with kopia's own message when it fails - nothing is recorded and the
    half-written config file is removed."""
    fields = dict(fields or {})
    missing = validate_fields(provider, fields)
    if missing:
        raise ValueError(" ".join(missing))
    spec = _spec(provider)
    if spec.get("password", True) and not (password or "").strip():
        raise ValueError("The repository password is required.")
    if verb == "connect" and provider == "filesystem":
        blocked = unreadable_entries(str(fields.get("path") or ""))
        if blocked:
            raise ValueError(
                f"KopiaLens (user {os.getuid()}) can't read {blocked} item(s) in this repository "
                "folder. Run KopiaLens as the user that writes the repository. In Docker, set "
                "PUID/PGID to that user, or leave them unset if kopia runs as root.")
    # The id + the managed config path are RESERVED before the kopia call: two overlapping
    # connects must never share an identity or a file. A failed connect gives the number back.
    with _CONNECT_LOCK:
        rid = repos.reserve_id()
        config_file = managed_config_path(rid, location, folder)   # a free name: cleanup below only removes what kopia made
        os.makedirs(os.path.dirname(config_file), exist_ok=True)
    log.info("repo id %s reserved for a new connection", rid)
    args = _build_args(verb, provider, fields, config_file, options)
    extra_env, stdin_text = secret_inputs(provider, fields)
    log.info("%s repo=%s provider=%s config=%s", verb, rid, provider, config_file)
    try:
        res = _run(args, password, extra_env=extra_env, stdin_text=stdin_text)
    except Exception:
        _remove_config_files(config_file)
        repos.release_id(rid)
        raise
    if res["returncode"] != 0:
        _remove_config_files(config_file)
        repos.release_id(rid)
        detail = _last_meaningful_line((res.get("stderr") or "") + "\n" + (res.get("stdout") or ""))
        log.warning("%s failed (%s): %s", verb, provider, detail or f"exit {res['returncode']}")
        audit.audit("generated", f"repo-{verb}", repo=rid,
                    summary={"provider": provider, "ok": False, "config": config_file},
                    rc=res["returncode"])
        raise ValueError(detail or f"kopia could not {verb} to the repository (exit {res['returncode']}).")
    status = {} if verb == "create" else _status_of(config_file)
    dup = None if allow_duplicate or verb == "create" else same_repository(
        config_file, status.get("uniqueIDHex") or "")
    if dup is not None:
        _disconnect(rid, config_file)
        _remove_config_files(config_file)
        repos.release_id(rid)
        raise DuplicateRepo(str(dup.get("id")), dup.get("name") or str(dup.get("id")))
    record = repos.add_record({
        "id": rid, "name": name or f"{spec['label']}", "short_name": short_name,
        "kind": "kopia", "config_file": config_file,
        "source": "created" if verb == "create" else "connected",
        "counts_as_backup": bool(counts_as_backup),
    })
    repos.capture_status(rid, status or None)
    status = repos.storage_info(rid)
    log.info("repo=%s %s (%s, %s)", rid, "created" if verb == "create" else "connected",
             provider, status.get("type") or "?")
    audit.audit("executed", f"repo-{verb}", repo=rid,
                summary={"provider": provider, "ok": True, "config": config_file,
                         "storage": status.get("type")})
    return record


def _last_meaningful_line(text: str) -> str:
    """kopia reports the real error last; the earlier lines are progress noise. Kept to one line so
    it can go straight into a UI message."""
    lines = [ln.strip() for ln in (text or "").splitlines() if ln.strip()]
    for ln in reversed(lines):
        if ln.lower().startswith(("to disable", "alternatively")):
            continue   # the update-check note that follows a success/failure
        return kopiabin.friendly_error(ln[:300])
    return ""


def read_config_file(config_file: str) -> dict:
    """kopia's own config JSON, or {} when it cannot be read. A connection config carries either
    ``storage`` (a storage connection) or ``apiServer`` (a repository server connection)."""
    try:
        with open(config_file, encoding="utf-8") as fh:
            data = json.load(fh)
        return data if isinstance(data, dict) else {}
    except Exception:  # noqa: BLE001 - unreadable config is a normal answer here
        return {}


def describe_config(config_file: str) -> dict:
    """Type facts for a config file, read directly (no spawn).

    The file DOES hold credentials (kopia marshals the storage options as-is; S3's secret key, B2's
    key, Azure's key/SAS/secret, GCS/GDrive's service-account JSON, SFTP/WebDAV passwords, rclone's
    embedded config). Every returned config therefore goes through `repos.scrub_storage_config()` -
    the scrub happens ON READ, so a credential can never reach a response or `repos.json`."""
    data = read_config_file(config_file)
    storage = data.get("storage") or {}
    api = data.get("apiServer") or {}
    if api:
        # repo/api_server_repository.go APIServerInfo: `url` + `serverCertFingerprint`
        return {"type": "server", "kind": "server", "label": "Kopia repository server",
                "config": repos.scrub_storage_config({
                    "url": api.get("url") or "",
                    "serverCertFingerprint": api.get("serverCertFingerprint") or ""})}
    stype = storage.get("type") or ""
    return {"type": stype, "kind": repos.storage_kind(stype),
            "label": stype or "unknown",
            "config": repos.scrub_storage_config(storage.get("config") or {})}


def _known_connections() -> tuple[dict[str, str], dict[str, str]]:
    """The store's kopia repositories by config file and by storage location (repo id values)."""
    from . import coexist
    default_cfg = os.path.join(kopia_config_dir(), "repository.config")
    known: dict[str, str] = {}
    known_storage: dict[str, str] = {}
    for rec in repos.all_records():
        if rec.get("kind", "kopia") != "kopia" or rec.get("demo"):
            continue   # a demo repo (the sample data) has no kopia connection at all
        # no config_file = kopia's own default connection
        path = rec.get("config_file") or default_cfg
        known[os.path.normcase(os.path.abspath(path))] = str(rec.get("id"))
        skey = coexist.storage_key(coexist.read_config(path))
        if skey:
            known_storage[skey] = str(rec.get("id"))
    return known, known_storage


# kopia writes this file at the top of every repository it keeps in a folder.
REPO_MARKER = "kopia.repository.f"
FIND_DEPTH = 3          # folder levels searched below each attached folder
_FIND_FOLDERS = 2000    # bounds for a slow or huge network share
_FIND_SECONDS = 3.0


def find_repo_folders(roots: list[str], depth: int = FIND_DEPTH) -> list[str]:
    """Folders under ``roots`` (breadth first, at most ``depth`` levels down) that hold a kopia
    repository. A repository's own folders are not searched."""
    found: list[str] = []
    queue = [(r, 0) for r in roots]
    deadline = time.monotonic() + _FIND_SECONDS
    seen = 0
    while queue and seen < _FIND_FOLDERS and time.monotonic() < deadline:
        folder, level = queue.pop(0)
        seen += 1
        if os.path.isfile(os.path.join(folder, REPO_MARKER)):
            if folder not in found:
                found.append(folder)
            continue
        if level >= depth:
            continue
        subs: list[str] = []
        try:
            with os.scandir(folder) as it:
                for e in it:
                    if time.monotonic() >= deadline or len(subs) >= _FIND_FOLDERS:
                        break
                    if not e.name.startswith(".") and e.is_dir(follow_symlinks=False):
                        subs.append(e.path)
        except OSError:
            continue
        queue.extend((s, level + 1) for s in sorted(subs))
    if queue:
        log.info("repository search stopped after %d folders", seen)
    return found


def detect_folders(search: bool = True) -> dict:
    """In Docker: the attached folders, and with ``search`` the kopia repositories inside them for setup
    to offer. Already-connected ones are marked, the same way as `detect_configs`."""
    from . import coexist, host
    if config.DEMO_INSTANCE or not host.in_docker():
        return {"docker": False, "attached": [], "folders": []}
    attached = host.attached_folders()
    if not search:
        return {"docker": True, "attached": attached, "folders": []}
    _, known_storage = _known_connections()
    folders = []
    for path in find_repo_folders(attached):
        skey = coexist.storage_key({"storage": {"type": "filesystem", "config": {"path": path}}})
        folders.append({"path": path, "in_store": bool(skey and known_storage.get(skey))})
    return {"docker": True, "attached": attached, "folders": folders}


def detect_configs() -> list[dict]:
    """Every kopia connection config found on this machine - the zero-typing path into KopiaLens.

    Both folders are scanned: kopia's own (KopiaUI's `repository-*.config` files and the CLI
    default) and KopiaLens's data folder for connections WE created there. Filesystem only (no
    spawn), reading the config JSON directly and scrubbing every credential out of it (see
    `describe_config`); it marks the ones already in the store."""
    if config.DEMO_INSTANCE:
        return []
    base = kopia_config_dir()
    ours = os.path.join(config.DATA_DIR, "configs")
    default_cfg = os.path.join(base, "repository.config")
    from . import coexist
    known, known_storage = _known_connections()

    kopiaui = kopiabin.kopiaui_uses_kopia_folder()
    blinkdisk = coexist.blinkdisk_vault_dir()
    out: list[dict] = []
    for folder in (base, ours, blinkdisk):
        if not os.path.isdir(folder):
            continue
        for name in sorted(os.listdir(folder)):
            if not name.endswith(".config"):
                continue
            path = os.path.join(folder, name)
            if not os.path.isfile(path):
                continue
            info = describe_config(path)
            key = os.path.normcase(os.path.abspath(path))
            in_kopia = os.path.normcase(folder) == os.path.normcase(base)
            is_vault = os.path.normcase(folder) == os.path.normcase(blinkdisk)
            if is_vault and not known.get(key):
                # A BlinkDisk vault is joined with KopiaLens's own connection (its password lives in
                # BlinkDisk's store), so "already added" means the same storage, not the same file.
                skey = coexist.storage_key(coexist.read_config(path))
                if skey and known_storage.get(skey):
                    known[key] = known_storage[skey]
            out.append({
                "config_file": path,
                "filename": name,
                "folder": "blinkdisk" if is_vault else ("kopia" if in_kopia else "data"),
                "kopiaui": in_kopia and kopiaui,
                "is_default": key == os.path.normcase(os.path.abspath(default_cfg)),
                "managed": is_managed_config(path),
                "type": info["type"], "kind": info["kind"], "label": info["label"],
                "config": info["config"],
                "description": str(read_config_file(path).get("description") or ""),   # kopia's own name
                "in_store": bool(known.get(key)),
                "repo_id": known.get(key, ""),
            })
    return out


def probe(config_file: str | None = None, repo: str | None = None) -> dict:
    """LIVE validation of one connection: `repository status --json` (an explicit user action -
    never on a polled request). Returns reachability, the unique id, storage type and capacity.

    A repository-SERVER connection reports no storage through this command (kopia's status JSON
    only fills storage/volume for a direct connection), so the type falls back to what the config
    file itself says."""
    if repo:
        if not repos.exists(repo):
            raise ValueError(f"unknown repo: {repo}")
        if config.is_demo(repo):   # no config file here does not mean kopia's default connection
            raise ValueError("Sample data has no kopia connection to check.")
        config_file = repos.config_path_for(repo)
    args = [kopiabin.exe()]
    if repo and not os.path.isfile(repos.connection_file(repo)):
        return {"ok": False, "config_file": config_file or "", "error": kopiabin.MISSING_CONNECTION,
                "missing_config": True, "type": "", "kind": "", "unique_id": "", "capacity": None,
                "available": None, "config": {}, "reconnect": reconnect_needs(repo)}
    if config_file:
        if not os.path.isfile(config_file):
            raise ValueError(f"config file not found: {config_file}")
        args += ["--config-file", config_file]
    args += ["repository", "status", "--json"]
    res = _run(args, None, timeout=120.0)
    out = {"ok": False, "config_file": config_file or "", "error": "", "type": "", "kind": "",
           "unique_id": "", "capacity": None, "available": None, "config": {}}
    if res["returncode"] != 0:
        out["error"] = _last_meaningful_line((res.get("stderr") or "") + "\n" + (res.get("stdout") or ""))
        out["error"] = out["error"] or f"kopia exited {res['returncode']}"
        return out
    try:
        data = json.loads(res["stdout"]) if (res["stdout"] or "").strip() else {}
    except ValueError:
        out["error"] = "kopia did not return a readable repository status"
        return out
    storage = (data or {}).get("storage") or {}
    volume = (data or {}).get("volume") or {}
    stype = storage.get("type") or ""
    config_facts = {}
    if not stype and config_file:
        config_facts = describe_config(config_file)
        stype = config_facts.get("type") or ""
    out.update({
        "ok": True, "unique_id": (data or {}).get("uniqueIDHex") or "", "type": stype,
        "kind": repos.storage_kind(stype),
        "config": repos.scrub_storage_config(storage.get("config")
                                             or config_facts.get("config") or {}),
        "capacity": volume.get("capacity"), "available": volume.get("available"),
        "error": "",
    })
    if repo:
        repos.capture_status(repo, data)
    return out


def summary(repo: str) -> dict:
    """What a connected repository holds, from the shared snapshot listing: source, computer and
    snapshot counts, when the newest snapshot finished, and the first-index size and time estimate."""
    from .sources import ListingFailed, sources_index
    if not repos.exists(repo):
        raise ValueError(f"unknown repo: {repo}")
    try:
        by_source = sources_index(repo)
    except ListingFailed as exc:
        raise ValueError(str(exc)) from exc
    from ..index.estimate import from_listing
    snaps = [s for lst in by_source.values() for s in lst]
    srcs = [s.get("source") or {} for s in snaps]
    return {
        "repo": repo,
        "snapshots": len(snaps),
        "sources": len(by_source),
        "hosts": len({s.get("host") for s in srcs if s.get("host")}),
        "newest": max((s.get("endTime") or s.get("startTime") or "" for s in snaps), default=""),
        "estimate": from_listing(by_source),
    }


def attach(config_file: str | None, name: str = "", short_name: str = "",
           counts_as_backup: bool = True, allow_duplicate: bool = False) -> dict:
    """Record an EXISTING kopia connection (KopiaUI's, the CLI default, a copied config). The file
    is never copied or rewritten - see the module docstring for why."""
    cfg = (config_file or "").strip() or None
    if cfg:
        cfg = os.path.abspath(cfg)
        if not os.path.isfile(cfg):
            raise ValueError(f"config file not found: {cfg}")
        facts = describe_config(cfg)
        if not facts["type"]:
            raise ValueError("that file is not a kopia connection config (no storage or server "
                             "settings inside)")
    else:
        cfg = None   # kopia's own default connection (repository.config)
        facts = {"type": "", "label": "default"}
    for rec in repos.all_records():
        existing = rec.get("config_file")
        if cfg is None and not existing and rec.get("kind", "kopia") == "kopia":
            raise ValueError(f"the default kopia connection is already attached as repo "
                             f"{rec.get('id')}")
        if cfg and existing and os.path.normcase(os.path.abspath(existing)) == os.path.normcase(cfg):
            raise ValueError(f"that connection is already attached as repo {rec.get('id')}")
    status = _status_of(cfg)
    if not allow_duplicate:
        dup = same_repository(cfg or os.path.join(kopia_config_dir(), "repository.config"),
                              status.get("uniqueIDHex") or "")
        if dup is not None:
            raise DuplicateRepo(str(dup.get("id")), dup.get("name") or str(dup.get("id")))
    with _CONNECT_LOCK:
        rid = repos.reserve_id()
    try:
        record = repos.add_record({
            "id": rid, "name": name or f"Repo {rid}", "short_name": short_name, "kind": "kopia",
            "config_file": cfg, "source": "attached", "counts_as_backup": bool(counts_as_backup),
            # Seed the type from the config file itself so the UI knows what it is before any kopia
            # call; a live status capture (below) can refine it with capacity.
            "storage": {"type": facts.get("type") or "", "config": facts.get("config") or {}},
        })
    except Exception:
        repos.release_id(rid)
        raise
    repos.capture_status(rid, status or None)   # live status; an offline repo just stays uncaptured
    audit.audit("executed", "repo-attach", repo=rid,
                summary={"config": cfg or "(default)", "type": facts.get("type")})
    return record


def unlock(repo: str, password: str) -> dict:
    """Re-persist the repository password for an attached connection whose password is not
    remembered (`kopia repository connect from-config` with the SAME config file - verified
    against kopia 0.23.1: the read completes before the rewrite, and the password then lives in
    the OS keyring / `<config>.kopia-password` as kopia normally stores it)."""
    rec = next((r for r in repos.all_records() if str(r.get("id")) == str(repo)), None)
    if rec is None:
        raise ValueError(f"unknown repo: {repo}")
    if rec.get("kind", "kopia") != "kopia":
        raise ValueError(f"repo {repo} is not a kopia repository")
    if rec.get("demo"):   # its missing config file is not kopia's default connection
        raise ValueError("Sample data has no kopia connection to unlock.")
    if not (password or "").strip():
        raise ValueError("Enter the repository password.")
    cfg = rec.get("config_file")
    if not cfg:
        cfg = os.path.join(kopia_config_dir(), "repository.config")
    if not os.path.isfile(cfg):
        raise ValueError(f"config file not found: {cfg}")
    describe = describe_config(cfg)
    if describe["type"] == "server":
        url = (describe["config"] or {}).get("url") or ""
        if not url:
            raise ValueError("the config does not carry a server URL")
        args = [kopiabin.exe(), "--config-file", cfg, "repository", "connect", "server",
                "--url", url, "--no-check-for-updates"]
        fingerprint = (describe["config"] or {}).get("serverCertFingerprint") or ""
        if fingerprint:
            args += ["--server-cert-fingerprint", fingerprint]
    else:
        args = [kopiabin.exe(), "--config-file", cfg, "repository", "connect", "from-config",
                "--file", cfg, "--no-check-for-updates"]
    res = _run(args, password, timeout=300.0)
    ok = res["returncode"] == 0
    audit.audit("executed", "repo-unlock", repo=repo, summary={"ok": ok}, rc=res["returncode"])
    if not ok:
        raise ValueError(_last_meaningful_line(res.get("stderr") or "") or
                         "kopia could not open the repository with that password.")
    status = probe(repo=repo)
    return {"ok": True, "status": status}


def _has_scrubbed(value) -> bool:
    if isinstance(value, dict):
        return any(_has_scrubbed(v) for v in value.values())
    if isinstance(value, list):
        return any(_has_scrubbed(v) for v in value)
    return value == repos.SCRUBBED


# Labels for the storage keys KopiaLens never keeps, asked for again on "Connect again".
_KEY_LABELS = {"secretAccessKey": "Secret access key", "sessionToken": "Session token",
               "key": "Application key", "storageKey": "Storage account key", "sasToken": "SAS token",
               "clientSecret": "Client secret", "password": "Password", "keyData": "Private key",
               "credentialsJSON": "Service account JSON"}


def reconnect_needs(repo: str) -> dict:
    """What "Connect again" asks for: ``keys`` (top-level storage keys KopiaLens never kept), or
    ``possible`` False when a key sits deeper than a field can fill (remove and add again)."""
    rec = config.repo_record(repo)
    storage = rec.get("storage") or {}
    stype, sconf = storage.get("type"), storage.get("config") or {}
    if not stype or stype == "server":
        return {"possible": False, "keys": []}
    keys = [k for k, v in sconf.items() if v == repos.SCRUBBED]
    deeper = any(_has_scrubbed(v) for k, v in sconf.items() if k not in keys)
    return {"possible": not deeper,
            "keys": [{"key": k, "label": _KEY_LABELS.get(k, k)} for k in keys]}


def reconnect(repo: str, password: str, keys: dict | None = None) -> dict:
    """Rebuild a missing connection file at its old path from the storage details KopiaLens kept,
    plus the storage keys the user enters again, so the repo keeps its id and index."""
    rec = next((r for r in repos.all_records() if str(r.get("id")) == str(repo)), None)
    if rec is None or rec.get("kind", "kopia") != "kopia" or rec.get("demo"):
        raise ValueError(f"unknown repo: {repo}")
    if not (password or "").strip():
        raise ValueError("Enter the repository password.")
    cfg = repos.connection_file(repo)
    if os.path.isfile(cfg):
        raise ValueError("The connection file is there. Use Check to see what's wrong.")
    storage = rec.get("storage") or {}
    stype, sconf = storage.get("type"), dict(storage.get("config") or {})
    needs = reconnect_needs(repo)
    if not needs["possible"]:
        raise ValueError("KopiaLens didn't keep everything this storage needs. "
                         "Remove this repository and add it again.")
    for item in needs["keys"]:
        sconf[item["key"]] = str((keys or {}).get(item["key"]) or "")
    os.makedirs(os.path.dirname(cfg), exist_ok=True)
    tmp = cfg + ".reconnect.json"
    with open(tmp, "w", encoding="utf-8") as fh:
        json.dump({"storage": {"type": stype, "config": sconf}}, fh)
    try:
        res = _run([kopiabin.exe(), "--config-file", cfg, "repository", "connect", "from-config",
                    "--file", tmp, "--no-check-for-updates"], password, timeout=300.0)
    finally:
        os.remove(tmp)
    ok = res["returncode"] == 0
    audit.audit("executed", "repo-reconnect", repo=repo, summary={"ok": ok}, rc=res["returncode"])
    if not ok:
        _remove_config_files(cfg)   # it didn't exist before this attempt
        raise ValueError(_last_meaningful_line(res.get("stderr") or "") or
                         "kopia could not open the repository with that password.")
    uid = _status_of(cfg).get("uniqueIDHex") or ""
    if rec.get("unique_id") and uid and uid != rec["unique_id"]:
        _disconnect(repo, cfg)
        _remove_config_files(cfg)
        raise ValueError("That storage now holds a different repository. Remove this one and add it again.")
    log.info("repo=%s connection file rebuilt at %s", repo, cfg)
    return {"ok": True, "status": probe(repo=repo)}


def _ours(path: str) -> bool:
    folder = os.path.normcase(os.path.abspath(os.path.join(config.DATA_DIR, "configs")))
    return os.path.normcase(os.path.dirname(os.path.abspath(path))) == folder


def take_connection_preview(repo: str) -> dict:
    """Moving or copying a repository's connection file into KopiaLens's folder: where from, where
    to, and who else uses the file now."""
    from . import coexist
    if config.repo_kind(repo) != "kopia" or config.is_demo(repo) or not repos.exists(repo):
        raise ValueError("This repository has no kopia connection file.")
    src = repos.connection_file(repo)
    if not os.path.isfile(src):
        raise ValueError("The connection file is missing. Use Check connection first.")
    view = coexist.repo_view(repo)
    norm = lambda p: os.path.normcase(os.path.abspath(p))  # noqa: E731
    users = sorted({r["label"] for r in view.get("running", [])
                    if r.get("app") != "kopialens" and norm(r["config"]) == norm(src)})
    shared = shared_with(src)
    if shared and shared not in users:
        users.append(shared)
    return {"repo": repo, "from": src, "to": managed_config_path(repo, "data"), "ours": _ours(src),
            "default": os.path.basename(src) == "repository.config", "used_by": users}


def take_connection(repo: str, mode: str, password: str) -> dict:
    """Make KopiaLens's own connection file from the current one (kopia files the password under
    the new path). ``move`` renames the old file so the other app stops loading it at its next
    start; ``copy`` leaves it."""
    from . import engine
    from .coexist import MOVED_SUFFIX
    if mode not in ("move", "copy"):
        raise ValueError("unknown mode")
    pre = take_connection_preview(repo)
    if pre["ours"]:
        raise ValueError("This connection file is already in KopiaLens's folder.")
    if not (password or "").strip():
        raise ValueError("Enter the repository password.")
    src, dst = pre["from"], pre["to"]
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    res = _run([kopiabin.exe(), "--config-file", dst, "repository", "connect", "from-config",
                "--file", src, "--no-check-for-updates"], password, timeout=300.0)
    if res["returncode"] != 0:
        _remove_config_files(dst)
        raise ValueError(_last_meaningful_line(res.get("stderr") or "")
                         or "kopia couldn't open the repository with that password.")
    fields = {"config_file": dst}
    if mode == "move":
        try:
            atomicfile.replace(src, src + MOVED_SUFFIX)
        except OSError as exc:
            _disconnect(repo, dst)
            _remove_config_files(dst)
            raise ValueError(f"Couldn't rename the old connection file: {exc}") from exc
        fields["engine_moved_from"] = src
    repos.set_engine_fields(repo, fields)
    audit.audit("executed", "repo-take-connection", repo=repo,
                summary={"mode": mode, "from": src, "to": dst})
    log.info("repo=%s connection %s to %s", repo, "moved" if mode == "move" else "copied", dst)
    if engine.running(repo) is not None:
        engine.restart(repo, "connection file changed")
    return {"ok": True, "repo": repos.detail(config.repo_record(repo)), "to": dst}


class SharedConnection(ValueError):
    """The connection file is also another app's (KopiaUI, BlinkDisk): a read-only switch applies to it too."""

    def __init__(self, app: str):
        self.app = app
        super().__init__(f"{app} uses this connection too. Read-only would stop its backups as well.")


def shared_with(config_file: str) -> str:
    """The other app that uses this connection file, or "" (KopiaUI opens every config in kopia's
    folder, BlinkDisk its vault configs)."""
    from . import coexist
    folder = os.path.normcase(os.path.dirname(os.path.abspath(config_file)))
    if folder == os.path.normcase(os.path.abspath(kopia_config_dir())) and kopiabin.kopiaui_uses_kopia_folder():
        return "KopiaUI"
    if folder == os.path.normcase(os.path.abspath(coexist.blinkdisk_vault_dir())):
        return "BlinkDisk"
    return ""


def set_readonly(repo: str, on: bool, shared_ok: bool = False) -> dict:
    """Switch kopia's own read-only connection on or off (`kopia repository set-client
    --read-only|--read-write`). It opens the repository, so the storage must be reachable."""
    rec = next((r for r in repos.all_records() if str(r.get("id")) == str(repo)), None)
    if rec is None or rec.get("kind", "kopia") != "kopia":
        raise ValueError(f"unknown kopia repository: {repo}")
    if rec.get("demo"):
        raise ValueError("Sample data has no kopia connection.")
    cfg = repos.connection_file(repo)
    if not os.path.isfile(cfg):
        raise ValueError(f"config file not found: {cfg}")
    if repos.kopia_readonly(repo) == bool(on):
        return {"ok": True, "repo": repos.detail(rec)}
    other = shared_with(cfg)
    if on and other and not shared_ok:
        raise SharedConnection(other)
    flag = "--read-only" if on else "--read-write"
    res = _run([kopiabin.exe(), "--config-file", cfg, "repository", "set-client", flag],
               None, timeout=300.0)
    ok = res["returncode"] == 0
    audit.audit("executed", "repo-readonly", repo=repo, summary={"on": bool(on), "ok": ok, "shared": other},
                rc=res["returncode"])
    if not ok:
        raise ValueError(_last_meaningful_line((res.get("stderr") or "") + "\n" + (res.get("stdout") or ""))
                         or "kopia could not change the connection.")
    log.info("repo=%s kopia read-only connection %s", repo, "on" if on else "off")
    try:
        from . import engine
        engine.wake()
    except Exception:  # noqa: BLE001 - the next reconcile applies it anyway
        pass
    return {"ok": True, "repo": repos.detail(rec)}


def remove_preview(repo: str) -> dict:
    """What removing this repo from KopiaLens would delete: the record plus every app-owned file
    derived from its id. The kopia repository itself is never touched."""
    rec = next((r for r in repos.all_records() if str(r.get("id")) == str(repo)), None)
    if rec is None:
        raise ValueError(f"unknown repo: {repo}")
    files, total = [], 0
    for path in repos.data_paths(repo):
        size = _size_of(path)
        total += size
        files.append({"path": path, "bytes": size})
    managed = is_managed_config(rec.get("config_file"))
    # Deleted only when the user ticks "delete the connection file too" - listed apart for that.
    config_files = [{"path": p, "bytes": _size_of(p)}
                    for p in (_config_siblings(rec["config_file"]) if managed else [])]
    return {"repo": repo, "name": rec.get("name") or repo, "paths": [f["path"] for f in files],
            "bytes": total, "files": files,
            "config_file": rec.get("config_file"), "managed_config": managed,
            "config_files": config_files,
            "kopia_repository_untouched": True}


def _size_of(path: str) -> int:
    try:
        if os.path.isfile(path):
            return os.path.getsize(path)
        total = 0
        for root, _dirs, files in os.walk(path):
            for name in files:
                try:
                    total += os.path.getsize(os.path.join(root, name))
                except OSError:
                    pass
        return total
    except OSError:
        return 0


def _disconnect(repo: str, config_file: str) -> None:
    """``kopia repository disconnect`` for a connection KopiaLens itself made: kopia then deletes
    the password it saved in the OS keychain and the connection's cache, which removing the files
    alone would leave behind. Local only, so it works with the storage offline."""
    if not os.path.isfile(config_file):
        return
    res = _run([kopiabin.exe(), "--config-file", config_file, "repository", "disconnect"], None,
               timeout=60)
    if res["returncode"] != 0:
        log.warning("repo=%s remove: kopia disconnect failed: %s", repo,
                    _last_meaningful_line(res.get("stderr") or ""))


def remove(repo: str, delete_config: bool = False) -> dict:
    """Remove a repo from KopiaLens: close its index generation, delete the app's own derived
    files, drop the record. The kopia repository and any config KopiaLens did not create are left
    alone. Returns what was deleted and what could not be (an open handle on Windows)."""
    from ..index import store   # lazy: repoconnect is importable before the store exists
    rec = next((r for r in repos.all_records() if str(r.get("id")) == str(repo)), None)
    if rec is None:
        raise ValueError(f"unknown repo: {repo}")
    from . import nightly
    if nightly.is_running(repo):
        raise ValueError(f"repo {repo} is being indexed right now - wait for the pass to finish")
    closed = store.close_repo(repo)
    # The record goes FIRST and must be saved: a failed save must not leave a record whose data
    # is already gone (it would re-index from scratch on the next start).
    try:
        repos.remove_record(repo)
    except OSError as exc:
        raise ValueError(f"could not save the repository list ({exc}) - nothing was removed") \
            from exc
    removed, failed = [], []
    for path in repos.data_paths(repo):
        try:
            if os.path.isdir(path):
                shutil.rmtree(path)
            else:
                os.remove(path)
            removed.append(path)
        except OSError as exc:
            failed.append({"path": path, "error": str(exc)})
            log.warning("repo=%s remove: could not delete %s: %s", repo, path, exc)
    state_cleaned = repos.forget_state(repo)
    config_deleted = ""
    if delete_config and is_managed_config(rec.get("config_file")):
        cfg = rec["config_file"]
        if rec.get("source") in ("created", "connected"):
            _disconnect(repo, cfg)
        _remove_config_files(cfg)
        config_deleted = cfg
    audit.audit("executed", "repo-remove", repo=repo,
                summary={"name": rec.get("name"), "removed": len(removed), "failed": len(failed),
                         "config_deleted": config_deleted, "state_cleaned": state_cleaned,
                         "generations_closed": closed.get("closed"),
                         "generations_busy": closed.get("busy")})
    return {"ok": True, "repo": repo, "removed": removed, "failed": failed,
            "state_cleaned": state_cleaned,
            "config_deleted": config_deleted, "generations": closed}

import json
import re
import sys
from pathlib import Path

repo = Path(__file__).resolve().parents[3]
root = repo / "svn_trunk/src/jd/plugins"


def read(p):
    return re.sub(
        r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*.*?\*/',
        lambda m: m[0] if m[0].startswith('"') else "",
        p.read_text(),
        flags=re.DOTALL,
    )


def method(s, n):
    m = re.search(
        r"(?m)^    (?:public|protected|private).*? "
        + n
        + r"\([^\n]*?\).*?\{\s*\n([\s\S]*?)^    }",
        s,
    )
    return " ".join(m[1].split()) if m else ""


def strings(s):
    return re.findall(r'"([^"]+)"', s)


classes = {
    p.stem: s
    for p in sorted((root / "hoster").glob("*.java"))
    if re.search(
        r"public class \w+ extends XFileSharingProBasic(?:SpecialFilejoker)?\b",
        s := read(p),
    )
}


def groups(c, s):
    if c in ("VoeSx", "FilemoonSx"):
        s = read(root / "decrypter" / f"{c}Crawler.java")
    d = method(s, "getPluginDomains")
    for g in re.findall(r"ret.add\(new String\[\] \{(.*?)\}\)", d):
        yield strings(g)
    if c == "TakefileLink":
        for sub in strings(method(s, "getVirtualPluginDomains").split("})")[0]):
            yield [sub if "." in sub else sub + ".takefile.link"]


src = repo / "rust/crates/jd-download/src"
legacy = {"UploadrarCom", "KatfileCom", "LulustreamCom"}
reserved = {"my3cloud.com"}
for module in [
    "gofile",
    "grab",
    "pixeldrain",
    "filester",
    "cyberfile",
    "kvs",
    "streamcash",
    "googledrive",
    "mediafire",
    "k2s",
    "turbobit",
    "rapidgator",
]:
    text = (src / f"{module}.rs").read_text()
    reserved.update(
        strings(
            re.search(
                r"pub const (?:DOMAINS|MIRRORS): .*? = \[(.*?)\];", text, re.DOTALL
            )[1]
        )
    )
    if module == "pixeldrain":
        reserved.add(re.search(r'ALT_DOMAIN: &str = "(.*?)"', text)[1])
folder = read(root / "decrypter/GenericXFileShareProFolder.java")
folders = {"nelion.me"}
for field in ["domains", "specialDomains"]:
    folders.update(
        strings(re.search(r"String\[\] " + field + r"\s*= ([^;]+);", folder)[1])
    )
rows = {}
for c, s in classes.items():
    if "MAIN_DOMAIN," in method(s, "getPluginDomains"):
        s = s.replace("MAIN_DOMAIN,", re.search(r'MAIN_DOMAIN = (".*?");', s)[1] + ",")
    for g in groups(c, s):
        names, domains = rows.setdefault(g[0], ([], []))
        names.append(c)
        domains.extend(g)
        if c == "TakefileLink" and len(g) == 1:
            folders.add(g[0])
owners = {host: host for host in rows}
for host, (names, domains) in rows.items():
    for d in domains:
        if "." not in d or d in reserved:
            print("excluded", d, names)
            continue
        if owners.setdefault(d, host) != host:
            print("conflict", d, owners[d], host)


def value(s, n, default):
    body = method(s, n)
    if not body:
        return default
    v = re.findall("return ([^;]+);", body)[-1]
    if v == "getMaxDownloadSelect()":
        config = re.search(r"public class (\w+) extends", s)[1]
        config = "Katfile" if config == "KatfileCom" else config
        path = (
            repo
            / f"svn_trunk/src/org/jdownloader/plugins/components/config/XFSConfig{config}.java"
        )
        return re.search(r"@DefaultIntValue\((\d+)\)", read(path))[1]
    if "getValidAccount" in v:
        return "false"
    assert re.fullmatch("true|false|-?[0-9]+", v), (n, v)
    return v


def policy(s):
    chunks = int(value(s, "getMaxChunks", "1"))
    cap = int(value(s, "getMaxSimultaneousFreeAnonymousDownloads", "1"))
    flags = []
    for n, flag in [
        ("isVideohoster_enforce_video_filename", "VideoName"),
        ("isVideohosterEmbed", "Embed"),
        ("preDownloadWaittimeSkippable", "SkipWait"),
        ("isImagehoster", "Image"),
        ("requiresWWW", "Www"),
    ]:
        if value(s, n, "false") == "true":
            flags.append(flag)
    if method(s, "getDllinkViaOfficialVideoDownload") or method(
        s, "getDllinkViaOfficialVideoDownloadNew"
    ):
        flags.append("Official")
    if "Boolean.TRUE" in method(s, "requiresCaptchaForOfficialVideoDownload"):
        flags.append("OfficialCaptcha")
    content = "Video" if "VideoName" in flags or "Embed" in flags else "Files"
    return [
        str(chunks) if chunks > 0 else "DIRECT_MAX_CHUNKS",
        value(s, "isResumeable", "false"),
        f"Some({cap})" if cap > 0 else "None",
        value(s, "supports_availablecheck_filesize_html", "true"),
        value(s, "supports_availablecheck_filename_abuse", "true"),
        content,
        "[" + ", ".join(flags) + "]",
    ]


out = []
count = 1
for host, (names, domains) in rows.items():
    ds = [
        d for d in dict.fromkeys(domains) if owners.get(d) == host and d not in reserved
    ]
    if len(names) > 1:
        print("shared", host, names)
    if not ds:
        print("no domains", host)
        continue
    assert ds[0] == host
    count += len(ds)
    if names[0] in legacy:
        continue
    s = classes[names[0]]
    dead = list(
        dict.fromkeys(
            d
            for name in names
            for d in strings(method(classes[name], "getDeadDomains"))
            if d in ds
        )
    )
    fs = [d for d in ds if d in folders]
    java = (
        names
        + ["XFileSharingProBasic"]
        + (["GenericXFileShareProFolder"] if fs else [])
    )
    fields = policy(s)
    if names[0] == "DoodstreamCom":
        fields[-2] = "DoodVideo"
    out.append(
        "    " + ", ".join([json.dumps(x) for x in [java, ds, dead, fs]] + fields) + ";"
    )
print(
    "classes",
    len(classes),
    "sites",
    len(out) + 4,
    "domains",
    count,
    "unmatched folders",
    folders - owners.keys(),
)
if missing := classes.keys() - {n for ns, _ in rows.values() for n in ns}:
    raise SystemExit(f"missing classes {missing}")
data = "catalog! {\n" + "\n".join(out) + "\n}\n"
path = src / "xfs/catalog.rs"
if "--check" in sys.argv:
    if path.read_text() != data:
        raise SystemExit("stale XFS catalog")
else:
    path.write_text(data)

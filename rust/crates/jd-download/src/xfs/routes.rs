use super::{Site, UrlKind, page::first_owned};
use crate::hostweb::text::rx;

pub(super) fn file(site: &Site, rest: &str) -> Option<(UrlKind, String)> {
    if rest.contains("\\r") || rest.contains("\\n") {
        return None;
    }
    let class = *site.java.first()?;
    let pattern = match class {
        "DoodstreamCom" => rx!(r"^/[ed]/([a-z0-9]+)$"),
        "VeevTo" => rx!(r"^/[ed]/([A-Za-z0-9]+)$"),
        "FilemoonSx" => rx!(r"^/(?:e|d|[a-z]{4})/([a-z0-9]+)(?:/[^/]+)?$"),
        "VoeSx" => rx!(r"^/(?:embed-|e/)?([a-z0-9]{12})(?:/[^/]+)?$"),
        "FilelionsTo" => rx!(r"^/[defv]/([a-z0-9]{12})$"),
        "StreamhideCom" => rx!(r"^/[devw]/([a-z0-9]{12})$"),
        "VinovoTo" => rx!(r"^/[de]/([a-z0-9]{12,})$"),
        "DigitalsiloCom" => rx!(r"^/storage/([a-z0-9]{12})$"),
        "MediaCm" => rx!(r"^/(?:d/)?([a-z0-9]{12})$"),
        "IsraCloud" | "ImagetwistCom" | "FappicCom" => rx!(r"^/([a-z0-9]{12})(?:/[^/]+)?$"),
        "GamovideoCom" => rx!(r"^/(?:embed-)?([a-z0-9]{12,})(?:/[^/]+)?$"),
        "NovaFileCom" => rx!(r"^/(?:embed-|file/)?([a-z0-9]{8,})(?:/[^/]+)?$"),
        "UplodNet" => rx!(r"^/([a-z0-9]+)$"),
        "UploadBoyCom" => rx!(r"^/(?:embed-|direct/)?([a-z0-9]{12})(?:/[^/]+)?$"),
        "DroploadIo" if rest.starts_with("/g/") => rx!(r"^/g/([a-z0-9]{12})$"),
        "EmbedriseCom" if rest.starts_with("/v/") => rx!(r"^/v/([a-z0-9]{12})$"),
        "DroploadIo" | "SupervideoTv" => rx!(r"^/(?:[dve]/|embed-)?([a-z0-9]{12})(?:\.html)?$"),
        "StreamsbNet" => rx!(r"^/(?:[dec]/|embed-)?([a-z0-9]{12})(?:/[^/]+)?$"),
        "VidmolyTo" => rx!(r"^/(?:dl?/|w/|v/|embed-)?([a-z0-9]{12})(?:/[^/]+|\.html)?$"),
        "VidhideCom" => rx!(r"^/(?:embed-|embed/|[defv]/|file/)?([a-z0-9]{12})(?:/[^/]+)?$"),
        "StreamwishCom" => rx!(r"^/(?:embed-|[def]/)?([a-z0-9]{12})(?:/[^/]+)?$"),
        "DeimosClick" | "WorldBytezCom" if rest.starts_with("/?") => {
            rx!(r"^/\?op=login&redirect=([a-z0-9]{12})$")
        }
        "ExLoadCom" if rest.starts_with("/dl?") => rx!(r"^/dl\?op=download1&id=([a-z0-9]{12})$"),
        "LarhuCom" if rest.starts_with("/play.php") => rx!(r"^/play\.php\?id=([a-z0-9]{12})$"),
        "GettSu" if rest.starts_with("/file/") => rx!(r"^/file/([a-z0-9]{12})/.+$"),
        "ImgSpiceCom" | "PixRouteCom" | "ViprIm"
            if rest.starts_with("/th/") || rest.starts_with("/i/") =>
        {
            rx!(r"^/(?:th|i)/\d+/([a-z0-9]{12})$")
        }
        "YoudboxCom" if rest.starts_with("/mp3embed-") => rx!(r"^/mp3embed-([a-z0-9]{12})$"),
        "TinyfilesCom" => rx!(r"^/(?:embed-)?([a-z0-9]{12}|[a-f0-9]{24})(?:/.+)?$"),
        "Up4everCom" | "PandafilesCom" | "VidrobaCom" | "DeimosClick" => {
            rx!(r"^/(?:embed-)?([a-z0-9]{12})(?:/[^/]+)?$")
        }
        _ => return standard(rest),
    };
    let Some(id) = first_owned(pattern, rest) else {
        return match class {
            "StreamwishCom" | "VidhideCom" | "Up4everCom" | "PandafilesCom" | "VidrobaCom"
                if rest.starts_with("/d/") =>
            {
                standard(rest)
            }
            "PandafilesCom" => {
                first_owned(rx!(r"^/([A-Za-z0-9]+)$"), rest).map(|id| (UrlKind::Short, id))
            }
            _ => None,
        };
    };
    let kind = if rest.starts_with("/d/") {
        UrlKind::Official
    } else if rest.starts_with("/e/") {
        UrlKind::EmbedE
    } else if rest.starts_with("/embed") {
        UrlKind::Embed
    } else {
        UrlKind::Normal
    };
    Some((kind, id))
}

fn standard(rest: &str) -> Option<(UrlKind, String)> {
    if let Some(id) = first_owned(rx!(r"^/d/([A-Za-z0-9]+)$"), rest) {
        return Some((
            if id.len() < 12 {
                UrlKind::Short
            } else {
                UrlKind::Official
            },
            id,
        ));
    }
    if let Some(id) = first_owned(rx!(r"^/e/([a-z0-9]{12})$"), rest) {
        return Some((UrlKind::EmbedE, id));
    }
    if let Some(id) = first_owned(rx!(r"^/embed-([a-z0-9]{12})\.html$"), rest) {
        return Some((UrlKind::Embed, id));
    }
    Some((
        UrlKind::Normal,
        first_owned(rx!(r"^/([a-z0-9]{12})(?:/[^\r\n]+)?$"), rest)?,
    ))
}

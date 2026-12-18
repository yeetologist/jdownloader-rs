use jd_download::{
    bulk::{Error, Sort, remove, select, sort},
    direct::Inbox,
};
use reqwest::Url;
use tempfile::tempdir;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn links() -> Result<[Url; 5]> {
    Ok([
        Url::parse("https://example.test/z.zip")?,
        Url::parse("https://a.example.test/A.ZIP")?,
        Url::parse("https://example.test:8080/b.txt")?,
        Url::parse("https://other.test/example.test")?,
        Url::parse("https://example.test/a.zip")?,
    ])
}

#[test]
fn positions_preserve_first_occurrence_across_overlaps() -> Result {
    let urls = links()?;
    assert_eq!(select(&urls, "all")?, [1, 2, 3, 4, 5]);
    assert_eq!(select(&urls, "1,3-5")?, [1, 3, 4, 5]);
    assert_eq!(select(&urls, " 3-4, 1, 3, 2-5, 1-1 ")?, [3, 4, 1, 2, 5]);
    assert_eq!(select(&[], "all")?, Vec::<u64>::new());
    assert_eq!(select(&[], "1"), Err(Error::UnknownLink));
    Ok(())
}

#[test]
fn filters_match_exact_hosts_or_literal_url_substrings() -> Result {
    let urls = links()?;
    assert_eq!(select(&urls, "host:EXAMPLE.test")?, [1, 3, 5]);
    assert_eq!(select(&urls, "text:.zip")?, [1, 2, 5]);
    assert_eq!(select(&urls, "text:/example.test")?, [1, 3, 4, 5]);
    assert_eq!(select(&urls, "text:.*")?, Vec::<u64>::new());
    assert_eq!(select(&urls, "host:absent.test")?, Vec::<u64>::new());
    Ok(())
}

#[test]
fn malformed_and_oversized_selections_fail_without_echoing_input() -> Result {
    let urls = links()?;
    for spec in [
        "",
        " ",
        "0",
        "+1",
        "6",
        "1,",
        ",1",
        "1,,2",
        "1,3-6",
        "4-2",
        "-1",
        "1-",
        "1-2-3",
        "all,1",
        "host:",
        "host:bad/path",
        "text: ",
        "1-18446744073709551615",
        "18446744073709551616",
    ] {
        assert!(select(&urls, spec).is_err(), "{spec:?}");
    }
    let error = select(&urls, "https://example.test/private")
        .err()
        .ok_or("accepted invalid spec")?;
    assert!(!format!("{error} {error:?}").contains("private"));
    assert_eq!(select(&urls, &"1".repeat(8193)), Err(Error::LimitExceeded));
    let many = vec![urls[0].clone(); 65_537];
    assert_eq!(select(&many, "all"), Err(Error::LimitExceeded));
    assert_eq!(select(&many, "1-65537"), Err(Error::LimitExceeded));
    assert_eq!(
        select(&many, "1-4096,".repeat(17).trim_end_matches(',')),
        Err(Error::LimitExceeded)
    );
    Ok(())
}

#[test]
fn sorting_keeps_original_positions_and_stable_host_ties() -> Result {
    let urls = links()?;
    let mut ids = select(&urls, "5,3,1,4,2")?;
    sort(&urls, &mut ids, Sort::Host)?;
    assert_eq!(ids, [2, 5, 3, 1, 4]);
    sort(&urls, &mut ids, Sort::Url)?;
    assert_eq!(ids, [2, 5, 1, 3, 4]);
    let mut invalid = [3, 1, 0];
    assert_eq!(
        sort(&urls, &mut invalid, Sort::Host),
        Err(Error::UnknownLink)
    );
    assert_eq!(invalid, [3, 1, 0]);
    Ok(())
}

#[tokio::test]
async fn removals_use_current_positions_even_after_gaps_and_reopen() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("inbox.db");
    let inbox = Inbox::open(&path).await?;
    let urls = links()?;
    for url in &urls {
        assert!(inbox.insert(url).await?);
    }
    remove(&inbox, &[4, 1, 4]).await?;
    drop(inbox);
    let inbox = Inbox::open(&path).await?;
    let remaining = inbox.list().await?;
    assert_eq!(
        remaining,
        [urls[1].clone(), urls[2].clone(), urls[4].clone()]
    );
    remove(&inbox, &select(&remaining, "host:example.test")?).await?;
    assert_eq!(inbox.list().await?, urls[1..2]);
    remove(&inbox, &[1]).await?;
    assert_eq!(inbox.list().await?, Vec::<Url>::new());
    Ok(())
}

#[tokio::test]
async fn invalid_positions_leave_inbox_unchanged_and_release_transaction() -> Result {
    let dir = tempdir()?;
    let inbox = Inbox::open(&dir.path().join("inbox.db")).await?;
    let urls = links()?;
    for url in &urls {
        inbox.insert(url).await?;
    }
    remove(&inbox, &[]).await?;
    for invalid in [0, 6, u64::MAX] {
        assert_eq!(
            remove(&inbox, &[2, 1, invalid]).await,
            Err(Error::UnknownLink)
        );
    }
    assert_eq!(
        remove(&inbox, &vec![1; 65_537]).await,
        Err(Error::LimitExceeded)
    );
    assert_eq!(inbox.list().await?, urls);
    remove(&inbox, &select(&urls, "all")?).await?;
    assert_eq!(inbox.list().await?, Vec::<Url>::new());
    Ok(())
}

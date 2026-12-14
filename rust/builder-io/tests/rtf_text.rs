use anyhow::Result;
use builder_io::{import, inspect};
use std::fs;

fn pages(input: &[u8]) -> Result<Vec<Vec<String>>> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("input.rtf");
    let project = dir.path().join("project");
    fs::write(&file, input)?;
    import(&file, &project, 1, None)?;
    Ok(inspect(&project)?
        .pages
        .into_iter()
        .map(|page| page.spans.into_iter().map(|s| s.transcription).collect())
        .collect())
}

#[test]
fn running_matter_and_editor_comments_do_not_add_words_or_pages() -> Result<()> {
    let text = pages(br"{\rtf1\ansi{\header Top}{\headerl Left}{\headerr Right}{\headerf\page First}{\footer Bottom}{\footerl Odd}{\footerr Even}{\footerf Initial}A{\annotation Note{\b bold}\page hidden}B\page C}")?;
    assert_eq!(text, [vec!["AB"], vec!["C"]]);
    Ok(())
}

#[test]
fn unicode_fallback_counts_control_words_symbols_and_binary_as_single_tokens() -> Result<()> {
    let text = pages(br"{\rtf1\ansi\uc1 Alpha\u8212\emdash Bravo\par Caf\u233\'e9!\u160\~Z\par A\u8212\bin3 {X}B\par\uc2 \u8212\emdash\'3fHi{\uc0\u169 Z}\u169??!}")?;
    assert_eq!(
        text,
        [vec!["Alpha—Bravo", "Café!\u{a0}Z", "A—B", "—Hi©Z©!"]]
    );
    assert!(pages(br"{\rtf1\uc1 A\u8212\bin99 ab}").is_err());
    Ok(())
}

#[test]
fn group_delimiters_end_the_fallback_before_the_first_real_character() -> Result<()> {
    let text =
        pages(br"{\rtf1\ansi\uc1 {\u233}X\u233{Y}Z\par \u-10179?\u-8704?{\b Go}\emdash End}")?;
    assert_eq!(text, [vec!["éXéYZ", "😀Go—End"]]);
    Ok(())
}

#[test]
fn only_the_utf8_signature_is_consumed_before_recording_source_offsets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("input.txt");
    let project = dir.path().join("project");
    let input = "\u{feff}\u{feff}سلام\nEnd";
    fs::write(&file, input)?;
    import(&file, &project, 1, None)?;
    let index = inspect(&project)?;
    let spans = &index.pages[0].spans;
    assert_eq!(spans[0].transcription, "\u{feff}سلام");
    assert_eq!(spans[0].locator["byte_start"], 3);
    assert_eq!(spans[0].locator["byte_end"], 14);
    assert_eq!(spans[1].locator["byte_start"], 15);
    Ok(())
}

#[test]
fn unicode_alternatives_preserve_the_selected_branch_and_group_scope() -> Result<()> {
    let text = pages(br"{\rtf1\ansi A{\upr{old\page text}{\*\ud{\b \u915?}}}B\par {\upr{?}{\*\ud{\uc0\u1587\u1604\u1575\u1605}}}!\par {\upr{visible}{\*\unknown hidden}}{\*\ud private}{\header{\upr{skip}{\*\ud ignored}}}Tail}")?;
    assert_eq!(text, [vec!["AΓB", "سلام!", "visibleTail"]]);
    Ok(())
}

#[test]
fn unicode_alternatives_step_over_escaped_and_counted_fallback_bytes() -> Result<()> {
    let text = pages(br"{\rtf1{\upr{\{old\}\bin3 }{{}{\*\ud{\upr{old}{\*\ud \u-10179?\u-8704?}}}}Z\page {\upr{only}}}")?;
    assert_eq!(text, [vec!["😀Z"], vec!["only"]]);
    Ok(())
}

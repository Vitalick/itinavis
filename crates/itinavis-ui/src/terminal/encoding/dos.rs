//! DOS code pages share the ASCII half. Each row below starts at 0x80 + 16 * row.
use super::Encoding;
use std::sync::LazyLock;

static CP437: LazyLock<Vec<char>> = LazyLock::new(|| {
    concat!(
        "ÇüéâäàåçêëèïîìÄÅ",
        "ÉæÆôöòûùÿÖÜ¢£¥₧ƒ",
        "áíóúñÑªº¿⌐¬½¼¡«»",
        "░▒▓│┤╡╢╖╕╣║╗╝╜╛┐",
        "└┴┬├─┼╞╟╚╔╩╦╠═╬╧",
        "╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀",
        "αßΓπΣσµτΦΘΩδ∞φε∩",
        "≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}",
    )
    .chars()
    .collect()
});

static CP850: LazyLock<Vec<char>> = LazyLock::new(|| {
    concat!(
        "ÇüéâäàåçêëèïîìÄÅ",
        "ÉæÆôöòûùÿÖÜø£Ø×ƒ",
        "áíóúñÑªº¿®¬½¼¡«»",
        "░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐",
        "└┴┬├─┼ãÃ╚╔╩╦╠═╬¤",
        "ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀",
        "ÓßÔÒõÕµþÞÚÛÙýÝ¯´",
        "\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}",
    )
    .chars()
    .collect()
});

static CP860: LazyLock<Vec<char>> = LazyLock::new(|| {
    concat!(
        "ÇüéâãàÁçêÊèÍÔìÃÂ",
        "ÉÀÈôõòÚùÌÕÜ¢£Ù₧Ó",
        "áíóúñÑªº¿Ò¬½¼¡«»",
        "░▒▓│┤╡╢╖╕╣║╗╝╜╛┐",
        "└┴┬├─┼╞╟╚╔╩╦╠═╬╧",
        "╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀",
        "αßΓπΣσµτΦΘΩδ∞φε∩",
        "≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}",
    )
    .chars()
    .collect()
});

static CP863: LazyLock<Vec<char>> = LazyLock::new(|| {
    concat!(
        "ÇüéâÂà¶çêëèïî‗À§",
        "ÉÈÊôËÏûù¤ÔÜ¢£ÙÛƒ",
        "¦´óú¨¸³¯Î⌐¬½¼¾«»",
        "░▒▓│┤╡╢╖╕╣║╗╝╜╛┐",
        "└┴┬├─┼╞╟╚╔╩╦╠═╬╧",
        "╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀",
        "αßΓπΣσµτΦΘΩδ∞φε∩",
        "≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}",
    )
    .chars()
    .collect()
});

pub(super) fn page(encoding: Encoding) -> Option<&'static [char]> {
    Some(match encoding {
        Encoding::Dos437 => &CP437,
        Encoding::Dos850 => &CP850,
        Encoding::Dos860 => &CP860,
        Encoding::Dos863 => &CP863,
        _ => return None,
    })
}

#[test]
fn dos_pages_round_trip_the_extended_character_set() {
    let source: Vec<u8> = (0..=255).collect();
    for &encoding in Encoding::ALL {
        let Some(chars) = page(encoding) else {
            continue;
        };
        assert_eq!(chars.len(), 128);
        let mut bytes = source.clone();
        super::Stream::default().decode(encoding, &mut bytes);
        assert_eq!(encoding.encode(bytes).unwrap(), source);
    }
}

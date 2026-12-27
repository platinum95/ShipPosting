//! AIS ship type numbers in words.

/// Kept short enough for the table. `None` if the number has no meaning.
pub fn describe(shiptype: u8) -> Option<&'static str> {
    Some(match shiptype {
        20..=29 => "Wing in ground",
        30 => "Fishing",
        31 | 32 => "Towing",
        33 => "Dredger",
        34 => "Diving",
        35 => "Military",
        36 => "Sailing",
        37 => "Pleasure craft",
        40..=49 => "High speed",
        50 => "Pilot",
        51 => "Rescue",
        52 => "Tug",
        53 => "Port tender",
        54 => "Anti-pollution",
        55 => "Police",
        56 | 57 => "Local vessel",
        58 => "Medical",
        59 => "Special craft",
        60..=69 => "Passenger",
        70..=79 => "Cargo",
        80..=89 => "Tanker",
        90..=99 => "Other",
        _ => return None,
    })
}

/// Whether the number says that it carries dangerous goods.
pub fn is_hazardous(shiptype: u8) -> bool {
    matches!(shiptype / 10, 2 | 4 | 6..=9) && matches!(shiptype % 10, 1..=4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_types() {
        assert_eq!(describe(70), Some("Cargo"));
        assert_eq!(describe(89), Some("Tanker"));
        assert_eq!(describe(52), Some("Tug"));
        for unused in [1, 19, 38, 39, 100, 255] {
            assert_eq!(describe(unused), None);
        }
        assert!(is_hazardous(71) && is_hazardous(84));
        assert!(!is_hazardous(70) && !is_hazardous(75) && !is_hazardous(52));
    }
}

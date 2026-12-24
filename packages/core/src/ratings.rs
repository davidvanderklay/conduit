/// The age a rating is meant for, such as 13 for "PG-13" and 16 for "FSK 16". `None` when the
/// rating says nothing about age, such as "NR", or is not known here.
pub fn rating_age(rating: &str) -> Option<u8> {
    let rating = rating.trim().to_uppercase();
    Some(match rating.as_str() {
        "G" | "U" | "TV-Y" | "TV-G" | "ALL" | "TP" | "L" | "ATP" => 0,
        "TV-Y7" | "TV-Y7-FV" => 7,
        "PG" | "TV-PG" => 8,
        "UA" => 12,
        "M" => 15,
        "R" | "TV-MA" => 17,
        "A" | "X" => 18,
        // Most others carry the age: PG-13, TV-14, NC-17, 12A, MA15+, FSK 16, -10, M/12.
        _ => {
            let digits = rating.trim_start_matches(|c: char| !c.is_ascii_digit());
            let end = digits.find(|c: char| !c.is_ascii_digit());
            let age = digits[..end.unwrap_or(digits.len())].parse().ok()?;
            // NC-17 and R18+ are both for adults.
            match age {
                17 if rating.starts_with("NC") => 18,
                0..=21 => age,
                _ => return None,
            }
        }
    })
}

/// Whether a profile limited to titles for people up to `max_age` may see one with this rating. A
/// title without a known rating stays hidden.
pub fn is_allowed(max_age: u8, rating: Option<&str>) -> bool {
    rating
        .and_then(rating_age)
        .is_some_and(|age| age <= max_age)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_age_of_a_rating() {
        for (rating, age) in [
            ("G", 0),
            ("tv-y7-fv", 7),
            (" PG ", 8),
            ("PG-13", 13),
            ("TV-14", 14),
            ("R", 17),
            ("TV-MA", 17),
            ("NC-17", 18),
            ("12A", 12),
            ("MA15+", 15),
            ("R18+", 18),
            ("FSK 16", 16),
            ("-10", 10),
            ("M/12", 12),
            ("0", 0),
        ] {
            assert_eq!(rating_age(rating), Some(age), "{rating}");
        }
        for rating in ["", "NR", "Unrated", "Not Rated", "1999", "٧"] {
            assert_eq!(rating_age(rating), None, "{rating}");
        }
    }

    #[test]
    fn hides_what_is_above_the_limit_or_has_no_rating() {
        assert!(is_allowed(10, Some("PG")));
        assert!(!is_allowed(10, Some("PG-13")));
        assert!(!is_allowed(10, Some("NR")));
        assert!(!is_allowed(10, None));
        assert!(is_allowed(14, Some("TV-14")));
    }
}

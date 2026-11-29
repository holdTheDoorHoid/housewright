//! Which "+1" numbers may get texts (review H2, D-222).
//!
//! The North American Numbering Plan covers the US, Canada, much of the
//! Caribbean and several non-geographic (toll-free, premium, personal)
//! ranges, all behind "+1". Texts to some Caribbean ranges are a classic
//! SMS-pumping target, so the server accepts only area codes of the 50
//! states and DC, from this list. Territories (Puerto Rico, the US Virgin
//! Islands, Guam, the Northern Mariana Islands, American Samoa) are left
//! out for now (D-06; Q-49). A test checks the list never overlaps the
//! known non-US and non-geographic codes below.

/// Area codes in service (or announced) in the 50 states and DC.
pub const US_AREA_CODES: &[u16] = &[
    // Alabama, Alaska, Arizona, Arkansas
    205, 251, 256, 334, 483, 659, 938, 907, 480, 520, 602, 623, 928, 327, 479, 501, 870,
    // California
    209, 213, 279, 310, 323, 341, 350, 357, 369, 408, 415, 424, 442, 510, 530, 559, 562, 619, 626,
    628, 650, 657, 661, 669, 707, 714, 738, 747, 760, 805, 818, 820, 831, 837, 840, 858, 909, 916,
    925, 949, 951, // Colorado, Connecticut, Delaware, DC
    303, 719, 720, 748, 970, 983, 203, 475, 860, 959, 302, 202, 771, // Florida
    239, 305, 321, 324, 352, 386, 407, 448, 561, 645, 656, 689, 727, 728, 754, 772, 786, 813, 850,
    863, 904, 941, 954, // Georgia, Hawaii, Idaho
    229, 404, 470, 478, 678, 706, 762, 770, 912, 943, 808, 208, 986,
    // Illinois, Indiana, Iowa, Kansas, Kentucky, Louisiana, Maine
    217, 224, 309, 312, 331, 447, 464, 618, 630, 708, 730, 773, 779, 815, 847, 861, 872, 219, 260,
    317, 463, 574, 765, 812, 930, 319, 515, 563, 641, 712, 316, 620, 785, 913, 270, 364, 502, 606,
    859, 225, 318, 337, 457, 504, 985, 207,
    // Maryland, Massachusetts, Michigan, Minnesota, Mississippi, Missouri
    227, 240, 301, 410, 443, 667, 339, 351, 413, 508, 617, 774, 781, 857, 978, 231, 248, 269, 313,
    517, 586, 616, 679, 734, 810, 906, 947, 989, 218, 320, 507, 612, 651, 763, 924, 952, 228, 601,
    662, 769, 235, 314, 417, 557, 573, 636, 660, 816, 975,
    // Montana, Nebraska, Nevada, New Hampshire, New Jersey, New Mexico
    406, 308, 402, 531, 702, 725, 775, 603, 201, 551, 609, 640, 732, 848, 856, 862, 908, 973, 505,
    575, // New York, North Carolina, North Dakota, Ohio, Oklahoma, Oregon
    212, 315, 329, 332, 347, 363, 516, 518, 585, 607, 624, 631, 646, 680, 716, 718, 838, 845, 914,
    917, 929, 934, 252, 336, 472, 704, 743, 828, 910, 919, 980, 984, 701, 216, 220, 234, 283, 326,
    330, 380, 419, 436, 440, 513, 567, 614, 740, 937, 405, 539, 572, 580, 918, 458, 503, 541, 971,
    // Pennsylvania, Rhode Island, South Carolina, South Dakota, Tennessee
    215, 223, 267, 272, 412, 445, 484, 570, 582, 610, 717, 724, 814, 835, 878, 401, 803, 821, 839,
    843, 854, 864, 605, 423, 615, 629, 731, 865, 901, 931,
    // Texas, Utah, Vermont, Virginia, Washington, West Virginia,
    // Wisconsin, Wyoming
    210, 214, 254, 281, 325, 346, 361, 409, 430, 432, 469, 512, 682, 713, 726, 737, 806, 817, 830,
    832, 903, 915, 936, 940, 945, 956, 972, 979, 385, 435, 801, 802, 276, 434, 540, 571, 686, 703,
    757, 804, 826, 948, 206, 253, 360, 425, 509, 564, 304, 681, 262, 274, 353, 414, 534, 608, 715,
    920, 307,
];

/// NANP codes that are not the 50 states or DC: Canada, the Caribbean
/// and Atlantic members, US territories, and non-geographic services
/// (toll-free, premium, personal, N11). Used by the test, and as a
/// second check.
pub const NOT_US: &[u16] = &[
    // Canada
    204, 226, 236, 249, 250, 257, 263, 289, 306, 343, 354, 365, 367, 368, 382, 387, 403, 416, 418,
    428, 431, 437, 438, 450, 460, 468, 474, 506, 514, 519, 548, 579, 581, 584, 587, 604, 613, 639,
    647, 672, 683, 705, 709, 742, 753, 778, 780, 782, 807, 819, 825, 867, 873, 879, 902, 905, 942,
    // Caribbean and Atlantic
    242, 246, 264, 268, 284, 345, 441, 473, 649, 658, 664, 721, 758, 767, 784, 809, 829, 849, 868,
    869, 876, // US territories (not offered yet)
    340, 670, 671, 684, 787, 939,
    // Non-geographic: personal, toll-free, premium, government, N11
    500, 521, 522, 523, 524, 525, 526, 527, 528, 529, 533, 544, 566, 577, 588, 600, 622, 700, 710,
    800, 833, 844, 855, 866, 877, 888, 900, 211, 311, 411, 511, 611, 711, 811, 911,
];

/// A "+1" number (E.164) that may get texts: a US area code from the
/// list, and a valid exchange (first digit 2 to 9, not N11).
pub fn us_mobile_ok(e164: &str) -> bool {
    let Some(d) = e164.strip_prefix("+1") else {
        return false;
    };
    if d.len() != 10 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let npa: u16 = d[..3].parse().unwrap_or(0);
    let nxx = &d.as_bytes()[3..6];
    let nxx_ok = nxx[0] >= b'2' && !(nxx[1] == b'1' && nxx[2] == b'1');
    nxx_ok && US_AREA_CODES.contains(&npa) && !NOT_US.contains(&npa)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_do_not_overlap_and_are_plausible() {
        for c in US_AREA_CODES {
            assert!(!NOT_US.contains(c), "{c} is on both lists");
            assert!((201..=989).contains(c), "{c}");
        }
        let mut u = US_AREA_CODES.to_vec();
        u.sort_unstable();
        u.dedup();
        assert_eq!(u.len(), US_AREA_CODES.len(), "no duplicates");
        assert!(u.len() > 330);
    }

    #[test]
    fn numbers() {
        assert!(us_mobile_ok("+12155550123"));
        assert!(us_mobile_ok("+19075550123"));
        for bad in [
            "+18765550123", // Jamaica
            "+18095550123", // Dominican Republic
            "+12845550123", // British Virgin Islands
            "+14165550123", // Toronto
            "+19005550123", // premium
            "+18005550123", // toll-free
            "+17875550123", // Puerto Rico (not yet)
            "+12151550123", // exchange starting 1
            "+12154110123", // N11 exchange
            "+447700900123",
            "2155550123",
        ] {
            assert!(!us_mobile_ok(bad), "{bad}");
        }
    }
}

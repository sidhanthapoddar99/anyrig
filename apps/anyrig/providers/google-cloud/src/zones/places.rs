//! Where Google's regions are. Google's own interface names only the region, so this table holds the town that
//! Google writes beside it. The degrees are those of the town, to a tenth, because they only serve to find the
//! nearest region. A region that is not here has no place, and nothing is decided by that.

pub(crate) struct Known {
    region: &'static str,
    pub(crate) town: &'static str,
    /// Two letters, as ISO 3166 has them.
    pub(crate) country: &'static str,
    /// Degrees north and east, in thousandths.
    pub(crate) at: (i32, i32),
}

const fn at(
    region: &'static str,
    town: &'static str,
    country: &'static str,
    at: (i32, i32),
) -> Known {
    Known {
        region,
        town,
        country,
        at,
    }
}

const KNOWN: [Known; 42] = [
    at("africa-south1", "Johannesburg", "ZA", (-26_200, 28_000)),
    at("asia-east1", "Changhua County", "TW", (24_100, 120_500)),
    at("asia-east2", "Hong Kong", "HK", (22_300, 114_200)),
    at("asia-northeast1", "Tokyo", "JP", (35_700, 139_700)),
    at("asia-northeast2", "Osaka", "JP", (34_700, 135_500)),
    at("asia-northeast3", "Seoul", "KR", (37_600, 127_000)),
    at("asia-south1", "Mumbai", "IN", (19_100, 72_900)),
    at("asia-south2", "Delhi", "IN", (28_700, 77_100)),
    at("asia-southeast1", "Singapore", "SG", (1_300, 103_800)),
    at("asia-southeast2", "Jakarta", "ID", (-6_200, 106_800)),
    at("australia-southeast1", "Sydney", "AU", (-33_900, 151_200)),
    at(
        "australia-southeast2",
        "Melbourne",
        "AU",
        (-37_800, 145_000),
    ),
    at("europe-central2", "Warsaw", "PL", (52_200, 21_000)),
    at("europe-north1", "Hamina", "FI", (60_600, 27_200)),
    at("europe-north2", "Stockholm", "SE", (59_300, 18_100)),
    at("europe-southwest1", "Madrid", "ES", (40_400, -3_700)),
    at("europe-west1", "St. Ghislain", "BE", (50_400, 3_800)),
    at("europe-west10", "Berlin", "DE", (52_500, 13_400)),
    at("europe-west12", "Turin", "IT", (45_100, 7_700)),
    at("europe-west2", "London", "GB", (51_500, -100)),
    at("europe-west3", "Frankfurt", "DE", (50_100, 8_700)),
    at("europe-west4", "Eemshaven", "NL", (53_400, 6_800)),
    at("europe-west6", "Zurich", "CH", (47_400, 8_500)),
    at("europe-west8", "Milan", "IT", (45_500, 9_200)),
    at("europe-west9", "Paris", "FR", (48_900, 2_400)),
    at("me-central1", "Doha", "QA", (25_300, 51_500)),
    at("me-central2", "Dammam", "SA", (26_400, 50_100)),
    at("me-west1", "Tel Aviv", "IL", (32_100, 34_800)),
    at(
        "northamerica-northeast1",
        "Montreal",
        "CA",
        (45_500, -73_600),
    ),
    at(
        "northamerica-northeast2",
        "Toronto",
        "CA",
        (43_700, -79_400),
    ),
    at("northamerica-south1", "Queretaro", "MX", (20_600, -100_400)),
    at("southamerica-east1", "Osasco", "BR", (-23_500, -46_800)),
    at("southamerica-west1", "Santiago", "CL", (-33_400, -70_700)),
    at("us-central1", "Council Bluffs", "US", (41_300, -95_900)),
    at("us-east1", "Moncks Corner", "US", (33_200, -80_000)),
    at("us-east4", "Ashburn", "US", (39_000, -77_500)),
    at("us-east5", "Columbus", "US", (40_000, -83_000)),
    at("us-south1", "Dallas", "US", (32_800, -96_800)),
    at("us-west1", "The Dalles", "US", (45_600, -121_200)),
    at("us-west2", "Los Angeles", "US", (34_100, -118_200)),
    at("us-west3", "Salt Lake City", "US", (40_800, -111_900)),
    at("us-west4", "Las Vegas", "US", (36_200, -115_100)),
];

pub(crate) fn of(region: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.region == region)
}

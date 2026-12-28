//! Airports by their three letters: the city people say, and its clock. Mail
//! often gives a time without a zone, and Windows has no list of its own.

use chrono_tz::Tz;

pub fn city(code: &str) -> Option<&'static str> {
    entry(code).map(|(_, city, _)| *city)
}

pub fn zone(code: &str) -> Option<Tz> {
    entry(code).and_then(|(_, _, zone)| zone.parse().ok())
}

fn entry(code: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    AIRPORTS.iter().find(|(c, ..)| *c == code)
}

#[rustfmt::skip]
const AIRPORTS: &[(&str, &str, &str)] = &[
    // Europe
    ("AMS", "Amsterdam", "Europe/Amsterdam"), ("RTM", "Rotterdam", "Europe/Amsterdam"), ("EIN", "Eindhoven", "Europe/Amsterdam"),
    ("BRU", "Brussels", "Europe/Brussels"), ("CRL", "Charleroi", "Europe/Brussels"), ("LUX", "Luxembourg", "Europe/Luxembourg"),
    ("LHR", "London Heathrow", "Europe/London"), ("LGW", "London Gatwick", "Europe/London"), ("STN", "London Stansted", "Europe/London"),
    ("LTN", "London Luton", "Europe/London"), ("LCY", "London City", "Europe/London"), ("SEN", "London Southend", "Europe/London"),
    ("MAN", "Manchester", "Europe/London"), ("BHX", "Birmingham", "Europe/London"), ("EDI", "Edinburgh", "Europe/London"),
    ("GLA", "Glasgow", "Europe/London"), ("BRS", "Bristol", "Europe/London"), ("LPL", "Liverpool", "Europe/London"),
    ("NCL", "Newcastle", "Europe/London"), ("LBA", "Leeds", "Europe/London"), ("ABZ", "Aberdeen", "Europe/London"),
    ("BFS", "Belfast", "Europe/London"), ("BHD", "Belfast City", "Europe/London"), ("DUB", "Dublin", "Europe/Dublin"),
    ("ORK", "Cork", "Europe/Dublin"), ("SNN", "Shannon", "Europe/Dublin"), ("KEF", "Reykjavík", "Atlantic/Reykjavik"),
    ("CDG", "Paris Charles de Gaulle", "Europe/Paris"), ("ORY", "Paris Orly", "Europe/Paris"), ("BVA", "Paris Beauvais", "Europe/Paris"),
    ("NCE", "Nice", "Europe/Paris"), ("LYS", "Lyon", "Europe/Paris"), ("MRS", "Marseille", "Europe/Paris"),
    ("TLS", "Toulouse", "Europe/Paris"), ("BOD", "Bordeaux", "Europe/Paris"), ("NTE", "Nantes", "Europe/Paris"),
    ("BSL", "Basel", "Europe/Zurich"), ("ZRH", "Zurich", "Europe/Zurich"), ("GVA", "Geneva", "Europe/Zurich"),
    ("BER", "Berlin", "Europe/Berlin"), ("FRA", "Frankfurt", "Europe/Berlin"), ("MUC", "Munich", "Europe/Berlin"),
    ("HAM", "Hamburg", "Europe/Berlin"), ("DUS", "Düsseldorf", "Europe/Berlin"), ("CGN", "Cologne", "Europe/Berlin"),
    ("STR", "Stuttgart", "Europe/Berlin"), ("HAJ", "Hanover", "Europe/Berlin"), ("NUE", "Nuremberg", "Europe/Berlin"),
    ("LEJ", "Leipzig", "Europe/Berlin"), ("BRE", "Bremen", "Europe/Berlin"), ("DRS", "Dresden", "Europe/Berlin"),
    ("FMM", "Memmingen", "Europe/Berlin"), ("HHN", "Hahn", "Europe/Berlin"), ("VIE", "Vienna", "Europe/Vienna"),
    ("SZG", "Salzburg", "Europe/Vienna"), ("INN", "Innsbruck", "Europe/Vienna"), ("GRZ", "Graz", "Europe/Vienna"),
    ("CPH", "Copenhagen", "Europe/Copenhagen"), ("BLL", "Billund", "Europe/Copenhagen"), ("AAL", "Aalborg", "Europe/Copenhagen"),
    ("ARN", "Stockholm Arlanda", "Europe/Stockholm"), ("BMA", "Stockholm Bromma", "Europe/Stockholm"), ("GOT", "Gothenburg", "Europe/Stockholm"),
    ("MMX", "Malmö", "Europe/Stockholm"), ("LLA", "Luleå", "Europe/Stockholm"), ("UME", "Umeå", "Europe/Stockholm"),
    ("OSL", "Oslo", "Europe/Oslo"), ("BGO", "Bergen", "Europe/Oslo"), ("TRD", "Trondheim", "Europe/Oslo"),
    ("SVG", "Stavanger", "Europe/Oslo"), ("TOS", "Tromsø", "Europe/Oslo"), ("HEL", "Helsinki", "Europe/Helsinki"),
    ("TLL", "Tallinn", "Europe/Tallinn"), ("RIX", "Riga", "Europe/Riga"), ("VNO", "Vilnius", "Europe/Vilnius"),
    ("WAW", "Warsaw", "Europe/Warsaw"), ("WMI", "Warsaw Modlin", "Europe/Warsaw"), ("KRK", "Kraków", "Europe/Warsaw"),
    ("GDN", "Gdańsk", "Europe/Warsaw"), ("WRO", "Wrocław", "Europe/Warsaw"), ("KTW", "Katowice", "Europe/Warsaw"),
    ("POZ", "Poznań", "Europe/Warsaw"), ("PRG", "Prague", "Europe/Prague"), ("BUD", "Budapest", "Europe/Budapest"),
    ("BTS", "Bratislava", "Europe/Bratislava"), ("LJU", "Ljubljana", "Europe/Ljubljana"), ("ZAG", "Zagreb", "Europe/Zagreb"),
    ("SPU", "Split", "Europe/Zagreb"), ("DBV", "Dubrovnik", "Europe/Zagreb"), ("BEG", "Belgrade", "Europe/Belgrade"),
    ("OTP", "Bucharest", "Europe/Bucharest"), ("CLJ", "Cluj", "Europe/Bucharest"), ("SOF", "Sofia", "Europe/Sofia"),
    ("ATH", "Athens", "Europe/Athens"), ("SKG", "Thessaloniki", "Europe/Athens"), ("HER", "Heraklion", "Europe/Athens"),
    ("CHQ", "Chania", "Europe/Athens"), ("RHO", "Rhodes", "Europe/Athens"), ("JTR", "Santorini", "Europe/Athens"),
    ("CFU", "Corfu", "Europe/Athens"), ("LCA", "Larnaca", "Asia/Nicosia"), ("PFO", "Paphos", "Asia/Nicosia"),
    ("MLA", "Malta", "Europe/Malta"), ("FCO", "Rome Fiumicino", "Europe/Rome"), ("CIA", "Rome Ciampino", "Europe/Rome"),
    ("MXP", "Milan Malpensa", "Europe/Rome"), ("LIN", "Milan Linate", "Europe/Rome"), ("BGY", "Milan Bergamo", "Europe/Rome"),
    ("VCE", "Venice", "Europe/Rome"), ("NAP", "Naples", "Europe/Rome"), ("BLQ", "Bologna", "Europe/Rome"),
    ("FLR", "Florence", "Europe/Rome"), ("PSA", "Pisa", "Europe/Rome"), ("TRN", "Turin", "Europe/Rome"),
    ("CTA", "Catania", "Europe/Rome"), ("PMO", "Palermo", "Europe/Rome"), ("BRI", "Bari", "Europe/Rome"),
    ("CAG", "Cagliari", "Europe/Rome"), ("OLB", "Olbia", "Europe/Rome"), ("VRN", "Verona", "Europe/Rome"),
    ("MAD", "Madrid", "Europe/Madrid"), ("BCN", "Barcelona", "Europe/Madrid"), ("AGP", "Málaga", "Europe/Madrid"),
    ("PMI", "Palma", "Europe/Madrid"), ("VLC", "Valencia", "Europe/Madrid"), ("SVQ", "Seville", "Europe/Madrid"),
    ("ALC", "Alicante", "Europe/Madrid"), ("BIO", "Bilbao", "Europe/Madrid"), ("IBZ", "Ibiza", "Europe/Madrid"),
    ("GRX", "Granada", "Europe/Madrid"), ("SCQ", "Santiago de Compostela", "Europe/Madrid"), ("LPA", "Gran Canaria", "Atlantic/Canary"),
    ("TFS", "Tenerife South", "Atlantic/Canary"), ("TFN", "Tenerife North", "Atlantic/Canary"), ("ACE", "Lanzarote", "Atlantic/Canary"),
    ("FUE", "Fuerteventura", "Atlantic/Canary"), ("LIS", "Lisbon", "Europe/Lisbon"), ("OPO", "Porto", "Europe/Lisbon"),
    ("FAO", "Faro", "Europe/Lisbon"), ("FNC", "Madeira", "Atlantic/Madeira"), ("PDL", "Ponta Delgada", "Atlantic/Azores"),
    ("IST", "Istanbul", "Europe/Istanbul"), ("SAW", "Istanbul Sabiha Gökçen", "Europe/Istanbul"), ("AYT", "Antalya", "Europe/Istanbul"),
    ("ESB", "Ankara", "Europe/Istanbul"), ("ADB", "Izmir", "Europe/Istanbul"),
    // Africa and the Middle East
    ("DXB", "Dubai", "Asia/Dubai"), ("DWC", "Dubai World Central", "Asia/Dubai"), ("AUH", "Abu Dhabi", "Asia/Dubai"),
    ("SHJ", "Sharjah", "Asia/Dubai"), ("DOH", "Doha", "Asia/Qatar"), ("BAH", "Bahrain", "Asia/Bahrain"),
    ("KWI", "Kuwait", "Asia/Kuwait"), ("MCT", "Muscat", "Asia/Muscat"), ("RUH", "Riyadh", "Asia/Riyadh"),
    ("JED", "Jeddah", "Asia/Riyadh"), ("AMM", "Amman", "Asia/Amman"), ("BEY", "Beirut", "Asia/Beirut"),
    ("TLV", "Tel Aviv", "Asia/Jerusalem"), ("CAI", "Cairo", "Africa/Cairo"), ("HRG", "Hurghada", "Africa/Cairo"),
    ("CMN", "Casablanca", "Africa/Casablanca"), ("RAK", "Marrakesh", "Africa/Casablanca"), ("AGA", "Agadir", "Africa/Casablanca"),
    ("TUN", "Tunis", "Africa/Tunis"), ("ALG", "Algiers", "Africa/Algiers"), ("LOS", "Lagos", "Africa/Lagos"),
    ("ACC", "Accra", "Africa/Accra"), ("ADD", "Addis Ababa", "Africa/Addis_Ababa"), ("NBO", "Nairobi", "Africa/Nairobi"),
    ("JNB", "Johannesburg", "Africa/Johannesburg"), ("CPT", "Cape Town", "Africa/Johannesburg"), ("DUR", "Durban", "Africa/Johannesburg"),
    ("MRU", "Mauritius", "Indian/Mauritius"),
    // India and its neighbours
    ("DEL", "Delhi", "Asia/Kolkata"), ("BOM", "Mumbai", "Asia/Kolkata"), ("BLR", "Bengaluru", "Asia/Kolkata"),
    ("HYD", "Hyderabad", "Asia/Kolkata"), ("MAA", "Chennai", "Asia/Kolkata"), ("CCU", "Kolkata", "Asia/Kolkata"),
    ("COK", "Kochi", "Asia/Kolkata"), ("AMD", "Ahmedabad", "Asia/Kolkata"), ("PNQ", "Pune", "Asia/Kolkata"),
    ("GOI", "Goa", "Asia/Kolkata"), ("GOX", "Goa Mopa", "Asia/Kolkata"), ("JAI", "Jaipur", "Asia/Kolkata"),
    ("LKO", "Lucknow", "Asia/Kolkata"), ("TRV", "Thiruvananthapuram", "Asia/Kolkata"), ("IXC", "Chandigarh", "Asia/Kolkata"),
    ("GAU", "Guwahati", "Asia/Kolkata"), ("PAT", "Patna", "Asia/Kolkata"), ("BBI", "Bhubaneswar", "Asia/Kolkata"),
    ("IDR", "Indore", "Asia/Kolkata"), ("NAG", "Nagpur", "Asia/Kolkata"), ("SXR", "Srinagar", "Asia/Kolkata"),
    ("VNS", "Varanasi", "Asia/Kolkata"), ("CJB", "Coimbatore", "Asia/Kolkata"), ("VTZ", "Visakhapatnam", "Asia/Kolkata"),
    ("CMB", "Colombo", "Asia/Colombo"), ("DAC", "Dhaka", "Asia/Dhaka"), ("KTM", "Kathmandu", "Asia/Kathmandu"),
    ("MLE", "Malé", "Indian/Maldives"), ("KHI", "Karachi", "Asia/Karachi"), ("LHE", "Lahore", "Asia/Karachi"),
    ("ISB", "Islamabad", "Asia/Karachi"),
    // East Asia and the Pacific
    ("SIN", "Singapore", "Asia/Singapore"), ("KUL", "Kuala Lumpur", "Asia/Kuala_Lumpur"), ("PEN", "Penang", "Asia/Kuala_Lumpur"),
    ("BKK", "Bangkok", "Asia/Bangkok"), ("DMK", "Bangkok Don Mueang", "Asia/Bangkok"), ("HKT", "Phuket", "Asia/Bangkok"),
    ("CNX", "Chiang Mai", "Asia/Bangkok"), ("SGN", "Ho Chi Minh City", "Asia/Ho_Chi_Minh"), ("HAN", "Hanoi", "Asia/Ho_Chi_Minh"),
    ("DAD", "Da Nang", "Asia/Ho_Chi_Minh"), ("PNH", "Phnom Penh", "Asia/Phnom_Penh"), ("CGK", "Jakarta", "Asia/Jakarta"),
    ("DPS", "Bali", "Asia/Makassar"), ("MNL", "Manila", "Asia/Manila"), ("CEB", "Cebu", "Asia/Manila"),
    ("HKG", "Hong Kong", "Asia/Hong_Kong"), ("MFM", "Macau", "Asia/Macau"), ("TPE", "Taipei", "Asia/Taipei"),
    ("PEK", "Beijing", "Asia/Shanghai"), ("PKX", "Beijing Daxing", "Asia/Shanghai"), ("PVG", "Shanghai Pudong", "Asia/Shanghai"),
    ("SHA", "Shanghai Hongqiao", "Asia/Shanghai"), ("CAN", "Guangzhou", "Asia/Shanghai"), ("SZX", "Shenzhen", "Asia/Shanghai"),
    ("CTU", "Chengdu", "Asia/Shanghai"), ("HGH", "Hangzhou", "Asia/Shanghai"), ("XIY", "Xi’an", "Asia/Shanghai"),
    ("ICN", "Seoul Incheon", "Asia/Seoul"), ("GMP", "Seoul Gimpo", "Asia/Seoul"), ("PUS", "Busan", "Asia/Seoul"),
    ("CJU", "Jeju", "Asia/Seoul"), ("NRT", "Tokyo Narita", "Asia/Tokyo"), ("HND", "Tokyo Haneda", "Asia/Tokyo"),
    ("KIX", "Osaka Kansai", "Asia/Tokyo"), ("ITM", "Osaka Itami", "Asia/Tokyo"), ("NGO", "Nagoya", "Asia/Tokyo"),
    ("FUK", "Fukuoka", "Asia/Tokyo"), ("CTS", "Sapporo", "Asia/Tokyo"), ("OKA", "Okinawa", "Asia/Tokyo"),
    ("SYD", "Sydney", "Australia/Sydney"), ("MEL", "Melbourne", "Australia/Melbourne"), ("BNE", "Brisbane", "Australia/Brisbane"),
    ("OOL", "Gold Coast", "Australia/Brisbane"), ("CNS", "Cairns", "Australia/Brisbane"), ("PER", "Perth", "Australia/Perth"),
    ("ADL", "Adelaide", "Australia/Adelaide"), ("CBR", "Canberra", "Australia/Sydney"), ("HBA", "Hobart", "Australia/Hobart"),
    ("AKL", "Auckland", "Pacific/Auckland"), ("WLG", "Wellington", "Pacific/Auckland"), ("CHC", "Christchurch", "Pacific/Auckland"),
    ("ZQN", "Queenstown", "Pacific/Auckland"), ("NAN", "Nadi", "Pacific/Fiji"), ("PPT", "Tahiti", "Pacific/Tahiti"),
    // North America
    ("JFK", "New York JFK", "America/New_York"), ("LGA", "New York LaGuardia", "America/New_York"), ("EWR", "Newark", "America/New_York"),
    ("BOS", "Boston", "America/New_York"), ("PHL", "Philadelphia", "America/New_York"), ("DCA", "Washington National", "America/New_York"),
    ("IAD", "Washington Dulles", "America/New_York"), ("BWI", "Baltimore", "America/New_York"), ("ATL", "Atlanta", "America/New_York"),
    ("CLT", "Charlotte", "America/New_York"), ("RDU", "Raleigh", "America/New_York"), ("MIA", "Miami", "America/New_York"),
    ("FLL", "Fort Lauderdale", "America/New_York"), ("MCO", "Orlando", "America/New_York"), ("TPA", "Tampa", "America/New_York"),
    ("PIT", "Pittsburgh", "America/New_York"), ("CLE", "Cleveland", "America/New_York"), ("DTW", "Detroit", "America/Detroit"),
    ("ORD", "Chicago O’Hare", "America/Chicago"), ("MDW", "Chicago Midway", "America/Chicago"), ("MSP", "Minneapolis", "America/Chicago"),
    ("STL", "St. Louis", "America/Chicago"), ("BNA", "Nashville", "America/Chicago"), ("DFW", "Dallas", "America/Chicago"),
    ("DAL", "Dallas Love Field", "America/Chicago"), ("IAH", "Houston", "America/Chicago"), ("HOU", "Houston Hobby", "America/Chicago"),
    ("AUS", "Austin", "America/Chicago"), ("SAT", "San Antonio", "America/Chicago"), ("MSY", "New Orleans", "America/Chicago"),
    ("MCI", "Kansas City", "America/Chicago"), ("DEN", "Denver", "America/Denver"), ("SLC", "Salt Lake City", "America/Denver"),
    ("PHX", "Phoenix", "America/Phoenix"), ("LAS", "Las Vegas", "America/Los_Angeles"), ("LAX", "Los Angeles", "America/Los_Angeles"),
    ("SFO", "San Francisco", "America/Los_Angeles"), ("OAK", "Oakland", "America/Los_Angeles"), ("SJC", "San Jose", "America/Los_Angeles"),
    ("SAN", "San Diego", "America/Los_Angeles"), ("SMF", "Sacramento", "America/Los_Angeles"), ("PDX", "Portland", "America/Los_Angeles"),
    ("SEA", "Seattle", "America/Los_Angeles"), ("ANC", "Anchorage", "America/Anchorage"), ("HNL", "Honolulu", "Pacific/Honolulu"),
    ("OGG", "Maui", "Pacific/Honolulu"), ("YYZ", "Toronto", "America/Toronto"), ("YTZ", "Toronto City", "America/Toronto"),
    ("YUL", "Montréal", "America/Toronto"), ("YOW", "Ottawa", "America/Toronto"), ("YQB", "Québec", "America/Toronto"),
    ("YHZ", "Halifax", "America/Halifax"), ("YWG", "Winnipeg", "America/Winnipeg"), ("YYC", "Calgary", "America/Edmonton"),
    ("YEG", "Edmonton", "America/Edmonton"), ("YVR", "Vancouver", "America/Vancouver"), ("SJU", "San Juan", "America/Puerto_Rico"),
    // Latin America
    ("MEX", "Mexico City", "America/Mexico_City"), ("NLU", "Mexico City Felipe Ángeles", "America/Mexico_City"), ("GDL", "Guadalajara", "America/Mexico_City"),
    ("MTY", "Monterrey", "America/Monterrey"), ("CUN", "Cancún", "America/Cancun"), ("HAV", "Havana", "America/Havana"),
    ("PUJ", "Punta Cana", "America/Santo_Domingo"), ("PTY", "Panama City", "America/Panama"), ("SJO", "San José", "America/Costa_Rica"),
    ("BOG", "Bogotá", "America/Bogota"), ("MDE", "Medellín", "America/Bogota"), ("CTG", "Cartagena", "America/Bogota"),
    ("UIO", "Quito", "America/Guayaquil"), ("GYE", "Guayaquil", "America/Guayaquil"), ("LIM", "Lima", "America/Lima"),
    ("CUZ", "Cusco", "America/Lima"), ("SCL", "Santiago", "America/Santiago"), ("EZE", "Buenos Aires", "America/Argentina/Buenos_Aires"),
    ("AEP", "Buenos Aires Aeroparque", "America/Argentina/Buenos_Aires"), ("MVD", "Montevideo", "America/Montevideo"), ("ASU", "Asunción", "America/Asuncion"),
    ("GRU", "São Paulo", "America/Sao_Paulo"), ("CGH", "São Paulo Congonhas", "America/Sao_Paulo"), ("GIG", "Rio de Janeiro", "America/Sao_Paulo"),
    ("SDU", "Rio de Janeiro Santos Dumont", "America/Sao_Paulo"), ("BSB", "Brasília", "America/Sao_Paulo"), ("SSA", "Salvador", "America/Bahia"),
    ("REC", "Recife", "America/Recife"), ("FOR", "Fortaleza", "America/Fortaleza"), ("POA", "Porto Alegre", "America/Sao_Paulo"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_airport_has_a_city_and_a_clock() {
        let mut codes = std::collections::HashSet::new();
        for (code, city, zone) in AIRPORTS {
            assert!(code.len() == 3 && codes.insert(code), "{code}");
            assert!(
                !city.is_empty() && zone.parse::<Tz>().is_ok(),
                "{code} {zone}"
            );
        }
        assert_eq!(city("LIS"), Some("Lisbon"));
        assert_eq!(zone("XXX"), None);
    }
}

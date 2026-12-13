//! The currencies restgeld offers (currency: Currency list): current ISO 4217 currencies of
//! countries and currency unions, with their decimals, symbol and name in their own language.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Money, MoneyError};

struct Info {
    code: &'static str,
    decimals: u8,
    /// The sign in common use, else the code (also for Arabic-script signs, which do not mix
    /// reliably with left-to-right numbers).
    symbol: &'static str,
    /// In the currency's main official language and script, not translated.
    name: &'static str,
}

const fn c(code: &'static str, decimals: u8, symbol: &'static str, name: &'static str) -> Info {
    Info { code, decimals, symbol, name }
}

/// Euro first, the rest sorted by code: the order of the list. Never remove an entry: settings
/// files and stored accounts keep naming it.
const TABLE: &[Info] = &[
    c("EUR", 2, "€", "Euro"),
    c("AED", 2, "AED", "درهم إماراتي"),
    c("AFN", 2, "AFN", "افغانی"),
    c("ALL", 2, "L", "Lek shqiptar"),
    c("AMD", 2, "֏", "Հայկական դրամ"),
    c("AOA", 2, "Kz", "Kwanza angolano"),
    c("ARS", 2, "$", "Peso argentino"),
    c("AUD", 2, "$", "Australian dollar"),
    c("AWG", 2, "ƒ", "Arubaanse florin"),
    c("AZN", 2, "₼", "Azərbaycan manatı"),
    c("BAM", 2, "KM", "Konvertibilna marka"),
    c("BBD", 2, "$", "Barbados dollar"),
    c("BDT", 2, "৳", "বাংলাদেশী টাকা"),
    c("BHD", 3, "BHD", "دينار بحريني"),
    c("BIF", 0, "FBu", "Franc burundais"),
    c("BMD", 2, "$", "Bermudian dollar"),
    c("BND", 2, "$", "Ringgit Brunei"),
    c("BOB", 2, "Bs", "Boliviano"),
    c("BRL", 2, "R$", "Real brasileiro"),
    c("BSD", 2, "$", "Bahamian dollar"),
    c("BTN", 2, "Nu.", "དངུལ་ཀྲམ"),
    c("BWP", 2, "P", "Pula"),
    c("BYN", 2, "Br", "Беларускі рубель"),
    c("BZD", 2, "$", "Belize dollar"),
    c("CAD", 2, "$", "Canadian dollar"),
    c("CDF", 2, "FC", "Franc congolais"),
    c("CHF", 2, "CHF", "Schweizer Franken"),
    c("CLP", 0, "$", "Peso chileno"),
    c("CNY", 2, "¥", "人民币"),
    c("COP", 2, "$", "Peso colombiano"),
    c("CRC", 2, "₡", "Colón costarricense"),
    c("CUP", 2, "$", "Peso cubano"),
    c("CVE", 2, "Esc", "Escudo cabo-verdiano"),
    c("CZK", 2, "Kč", "Koruna česká"),
    c("DJF", 0, "Fdj", "Franc djiboutien"),
    c("DKK", 2, "kr.", "Dansk krone"),
    c("DOP", 2, "RD$", "Peso dominicano"),
    c("DZD", 2, "DZD", "دينار جزائري"),
    c("EGP", 2, "E£", "جنيه مصري"),
    c("ERN", 2, "Nfk", "ናቕፋ"),
    c("ETB", 2, "Br", "የኢትዮጵያ ብር"),
    c("FJD", 2, "$", "Fijian dollar"),
    c("FKP", 2, "£", "Falkland Islands pound"),
    c("GBP", 2, "£", "Pound sterling"),
    c("GEL", 2, "₾", "ქართული ლარი"),
    c("GHS", 2, "₵", "Ghana cedi"),
    c("GIP", 2, "£", "Gibraltar pound"),
    c("GMD", 2, "D", "Gambian dalasi"),
    c("GNF", 0, "FG", "Franc guinéen"),
    c("GTQ", 2, "Q", "Quetzal"),
    c("GYD", 2, "$", "Guyanese dollar"),
    c("HKD", 2, "$", "港元"),
    c("HNL", 2, "L", "Lempira"),
    c("HTG", 2, "G", "Gourde haïtienne"),
    c("HUF", 2, "Ft", "Magyar forint"),
    c("IDR", 2, "Rp", "Rupiah Indonesia"),
    c("ILS", 2, "₪", "שקל חדש"),
    c("INR", 2, "₹", "भारतीय रुपया"),
    c("IQD", 3, "IQD", "دينار عراقي"),
    c("IRR", 2, "IRR", "ریال ایران"),
    c("ISK", 0, "kr", "Íslensk króna"),
    c("JMD", 2, "$", "Jamaican dollar"),
    c("JOD", 3, "JOD", "دينار أردني"),
    c("JPY", 0, "¥", "日本円"),
    c("KES", 2, "KSh", "Shilingi ya Kenya"),
    c("KGS", 2, "сом", "Кыргыз сому"),
    c("KHR", 2, "៛", "រៀលកម្ពុជា"),
    c("KMF", 0, "CF", "Franc comorien"),
    c("KPW", 2, "₩", "조선 원"),
    c("KRW", 0, "₩", "대한민국 원"),
    c("KWD", 3, "KWD", "دينار كويتي"),
    c("KYD", 2, "$", "Cayman Islands dollar"),
    c("KZT", 2, "₸", "Қазақстан теңгесі"),
    c("LAK", 2, "₭", "ກີບລາວ"),
    c("LBP", 2, "LBP", "ليرة لبنانية"),
    c("LKR", 2, "Rs", "ශ්‍රී ලංකා රුපියල්"),
    c("LRD", 2, "$", "Liberian dollar"),
    c("LSL", 2, "L", "Loti"),
    c("LYD", 3, "LYD", "دينار ليبي"),
    c("MAD", 2, "MAD", "درهم مغربي"),
    c("MDL", 2, "L", "Leu moldovenesc"),
    c("MGA", 2, "Ar", "Ariary malagasy"),
    c("MKD", 2, "ден", "Македонски денар"),
    c("MMK", 2, "K", "မြန်မာ ကျပ်"),
    c("MNT", 2, "₮", "Монгол төгрөг"),
    c("MOP", 2, "MOP$", "澳門元"),
    c("MRU", 2, "UM", "أوقية موريتانية"),
    c("MUR", 2, "Rs", "Roupie mauricienne"),
    c("MVR", 2, "Rf", "ދިވެހި ރުފިޔާ"),
    c("MWK", 2, "MK", "Malawian kwacha"),
    c("MXN", 2, "$", "Peso mexicano"),
    c("MYR", 2, "RM", "Ringgit Malaysia"),
    c("MZN", 2, "MT", "Metical moçambicano"),
    c("NAD", 2, "$", "Namibian dollar"),
    c("NGN", 2, "₦", "Naira"),
    c("NIO", 2, "C$", "Córdoba"),
    c("NOK", 2, "kr", "Norsk krone"),
    c("NPR", 2, "रू", "नेपाली रुपैयाँ"),
    c("NZD", 2, "$", "New Zealand dollar"),
    c("OMR", 3, "OMR", "ريال عماني"),
    c("PAB", 2, "B/.", "Balboa panameño"),
    c("PEN", 2, "S/", "Sol peruano"),
    c("PGK", 2, "K", "Kina"),
    c("PHP", 2, "₱", "Piso ng Pilipinas"),
    c("PKR", 2, "Rs", "پاکستانی روپیہ"),
    c("PLN", 2, "zł", "Złoty polski"),
    c("PYG", 0, "₲", "Guaraní paraguayo"),
    c("QAR", 2, "QAR", "ريال قطري"),
    c("RON", 2, "lei", "Leu românesc"),
    c("RSD", 2, "дин.", "Српски динар"),
    c("RUB", 2, "₽", "Российский рубль"),
    c("RWF", 0, "FRw", "Franc rwandais"),
    c("SAR", 2, "SAR", "ريال سعودي"),
    c("SBD", 2, "$", "Solomon Islands dollar"),
    c("SCR", 2, "Rs", "Roupie seychelloise"),
    c("SDG", 2, "SDG", "جنيه سوداني"),
    c("SEK", 2, "kr", "Svensk krona"),
    c("SGD", 2, "$", "Singapore dollar"),
    c("SHP", 2, "£", "Saint Helena pound"),
    c("SLE", 2, "Le", "Sierra Leonean leone"),
    c("SOS", 2, "Sh", "Shilin Soomaali"),
    c("SRD", 2, "$", "Surinaamse dollar"),
    c("SSP", 2, "£", "South Sudanese pound"),
    c("STN", 2, "Db", "Dobra são-tomense"),
    c("SVC", 2, "₡", "Colón salvadoreño"),
    c("SYP", 2, "SYP", "ليرة سورية"),
    c("SZL", 2, "E", "Lilangeni"),
    c("THB", 2, "฿", "บาทไทย"),
    c("TJS", 2, "TJS", "Сомонии тоҷикӣ"),
    c("TMT", 2, "TMT", "Türkmen manady"),
    c("TND", 3, "TND", "دينار تونسي"),
    c("TOP", 2, "T$", "Paʻanga"),
    c("TRY", 2, "₺", "Türk lirası"),
    c("TTD", 2, "$", "Trinidad and Tobago dollar"),
    c("TWD", 2, "$", "新臺幣"),
    c("TZS", 2, "TSh", "Shilingi ya Tanzania"),
    c("UAH", 2, "₴", "Українська гривня"),
    c("UGX", 0, "USh", "Ugandan shilling"),
    c("USD", 2, "$", "US dollar"),
    c("UYU", 2, "$", "Peso uruguayo"),
    c("UZS", 2, "soʻm", "Oʻzbek soʻmi"),
    c("VED", 2, "Bs.D", "Bolívar digital"),
    c("VES", 2, "Bs.S", "Bolívar soberano"),
    c("VND", 0, "₫", "Đồng Việt Nam"),
    c("VUV", 0, "VT", "Vatu"),
    c("WST", 2, "WS$", "Tālā Sāmoa"),
    c("XAF", 0, "FCFA", "Franc CFA (BEAC)"),
    c("XCD", 2, "$", "East Caribbean dollar"),
    c("XCG", 2, "Cg", "Caribische gulden"),
    c("XOF", 0, "FCFA", "Franc CFA (BCEAO)"),
    c("XPF", 0, "XPF", "Franc CFP"),
    c("YER", 2, "YER", "ريال يمني"),
    c("ZAR", 2, "R", "South African rand"),
    c("ZMW", 2, "K", "Zambian kwacha"),
    c("ZWG", 2, "ZiG", "Zimbabwe Gold"),
];

/// One currency of the list. Stored and serialised as its ISO 4217 code.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Currency(u8);

impl Currency {
    pub const EUR: Currency = Currency(0);

    /// The currency with this code (any case), if restgeld knows it.
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.trim();
        TABLE.iter().position(|c| c.code.eq_ignore_ascii_case(code)).and_then(|i| u8::try_from(i).ok()).map(Self)
    }

    /// Every currency in list order: Euro first, then by code.
    pub fn all() -> impl Iterator<Item = Currency> {
        (0..TABLE.len()).filter_map(|i| u8::try_from(i).ok()).map(Self)
    }

    fn info(self) -> &'static Info {
        &TABLE[usize::from(self.0)]
    }

    pub fn code(self) -> &'static str {
        self.info().code
    }

    /// Digits after the decimal mark: 2 for the euro, 0 for the yen, 3 for the Kuwaiti dinar.
    pub fn decimals(self) -> u32 {
        u32::from(self.info().decimals)
    }

    pub fn symbol(self) -> &'static str {
        self.info().symbol
    }

    /// The name in the currency's own language.
    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// Smallest units in one unit of the currency: 100 for the euro, 1 for the yen.
    pub fn unit(self) -> i64 {
        10_i64.pow(self.decimals())
    }

    /// Whether the code, symbol or name contains `query`, ignoring case; an empty query matches.
    pub fn matches(self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        [self.code(), self.symbol(), self.name()].iter().any(|s| s.to_lowercase().contains(&query))
    }

    /// Reads a decimal amount with `.` as separator, as found in ISO 20022 files.
    pub fn parse_decimal(self, input: &str) -> Result<Money, MoneyError> {
        Money::parse_decimal(input, self.decimals())
    }
}

impl Default for Currency {
    fn default() -> Self {
        Self::EUR
    }
}

impl fmt::Debug for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl Serialize for Currency {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

impl<'de> Deserialize<'de> for Currency {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let code = String::deserialize(d)?;
        Self::from_code(&code).ok_or_else(|| serde::de::Error::custom(format!("unknown currency {code:?}")))
    }
}

#[cfg(test)]
mod tests {
    use serde::de::value::{Error, StrDeserializer};

    use super::*;

    #[test]
    fn euro_first_then_sorted_by_code_without_duplicates() {
        let codes: Vec<&str> = Currency::all().map(Currency::code).collect();
        assert_eq!(codes[..3], ["EUR", "AED", "AFN"]);
        assert!(codes[1..].windows(2).all(|w| w[0] < w[1]), "sorted and unique after the euro");
        assert!(!codes[1..].contains(&"EUR"));
        assert!(codes.iter().all(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase())));
    }

    #[test]
    fn only_currencies_of_countries() {
        for code in ["XAU", "XDR", "XTS", "BOV", "CHE", "USN", "HRK", "BGN"] {
            assert_eq!(Currency::from_code(code), None, "{code}");
        }
        assert!(Currency::all().count() > 140);
    }

    #[test]
    fn decimals_and_units() {
        let get = |code| Currency::from_code(code).unwrap();
        assert_eq!((get("EUR").decimals(), get("EUR").unit()), (2, 100));
        assert_eq!((get("JPY").decimals(), get("JPY").unit()), (0, 1));
        assert_eq!((get("KWD").decimals(), get("KWD").unit()), (3, 1000));
        assert_eq!(get("chf"), get("CHF"), "codes are found in any case");
    }

    #[test]
    fn search_by_code_symbol_and_name() {
        let found = |q: &str| Currency::all().filter(|c| c.matches(q)).map(Currency::code).collect::<Vec<_>>();
        assert_eq!(found("chf"), ["CHF"]);
        assert_eq!(found("złoty"), ["PLN"]);
        assert_eq!(found("ZŁOTY"), ["PLN"]);
        assert_eq!(found("日本"), ["JPY"]);
        assert!(found("€").contains(&"EUR"));
        assert_eq!(found("").len(), Currency::all().count());
    }

    #[test]
    fn serialised_as_its_code() {
        let read = |s: &str| Currency::deserialize(StrDeserializer::<Error>::new(s));
        assert_eq!(read("CHF").unwrap().code(), "CHF");
        assert!(read("XAU").is_err());
        assert_eq!(format!("{:?}", Currency::EUR), "EUR");
    }
}

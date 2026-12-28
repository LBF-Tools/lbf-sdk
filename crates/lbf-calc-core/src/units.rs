// SPDX-License-Identifier: MIT
//! Built-in unit tables. Each unit converts to its dimension's base unit as
//! `base = (value + offset) * factor` (offset is only used by temperatures).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dim {
    Length,
    Mass,
    Time,
    Area,
    Volume,
    Speed,
    Data,
    Temperature,
    Energy,
    Pressure,
    Angle,
    Power,
}

#[derive(Debug, PartialEq)]
pub struct Unit {
    pub dim: Dim,
    /// Display symbol.
    pub symbol: &'static str,
    pub names: &'static [&'static str],
    pub factor: f64,
    pub offset: f64,
    /// Exact factor as a decimal string (used for exact conversions when available).
    pub exact: &'static str,
}

macro_rules! u {
    ($dim:ident, $sym:expr, [$($n:expr),*], $f:expr, $exact:expr) => {
        Unit { dim: Dim::$dim, symbol: $sym, names: &[$($n),*], factor: $f, offset: 0.0, exact: $exact }
    };
}

pub static UNITS: &[Unit] = &[
    // Length (m)
    u!(Length, "m", ["m", "meter", "meters", "metre", "metres", "متر"], 1.0, "1"),
    u!(Length, "km", ["km", "kilometer", "kilometers", "kilometre", "kilometres", "کیلومتر"], 1000.0, "1000"),
    u!(Length, "cm", ["cm", "centimeter", "centimeters", "سانتیمتر", "سانتی‌متر"], 0.01, "0.01"),
    u!(Length, "mm", ["mm", "millimeter", "millimeters", "میلیمتر", "میلی‌متر"], 0.001, "0.001"),
    u!(Length, "µm", ["um", "µm", "micrometer", "micrometers", "micron"], 1e-6, "0.000001"),
    u!(Length, "nm", ["nm", "nanometer", "nanometers"], 1e-9, "0.000000001"),
    u!(Length, "mi", ["mi", "mile", "miles", "مایل"], 1609.344, "1609.344"),
    u!(Length, "yd", ["yd", "yard", "yards"], 0.9144, "0.9144"),
    u!(Length, "ft", ["ft", "foot", "feet", "فوت"], 0.3048, "0.3048"),
    u!(Length, "inch", ["inch", "inches", "اینچ"], 0.0254, "0.0254"),
    u!(Length, "nmi", ["nmi", "nauticalmile", "nauticalmiles"], 1852.0, "1852"),
    // Mass (kg)
    u!(Mass, "kg", ["kg", "kilogram", "kilograms", "kilo", "kilos", "کیلوگرم", "کیلو"], 1.0, "1"),
    u!(Mass, "g", ["g", "gram", "grams", "گرم"], 0.001, "0.001"),
    u!(Mass, "mg", ["mg", "milligram", "milligrams", "میلیگرم"], 1e-6, "0.000001"),
    u!(Mass, "t", ["t", "tonne", "tonnes", "ton", "tons", "تن"], 1000.0, "1000"),
    u!(Mass, "lb", ["lb", "lbs", "pound", "pounds", "پوند"], 0.45359237, "0.45359237"),
    u!(Mass, "oz", ["oz", "ounce", "ounces", "اونس"], 0.028349523125, "0.028349523125"),
    u!(Mass, "st", ["st", "stone", "stones"], 6.35029318, "6.35029318"),
    // Time (s)
    u!(Time, "s", ["s", "sec", "secs", "second", "seconds", "ثانیه"], 1.0, "1"),
    u!(Time, "ms", ["ms", "millisecond", "milliseconds", "میلی‌ثانیه"], 0.001, "0.001"),
    u!(Time, "min", ["min", "mins", "minute", "minutes", "دقیقه"], 60.0, "60"),
    u!(Time, "h", ["h", "hr", "hrs", "hour", "hours", "ساعت"], 3600.0, "3600"),
    u!(Time, "d", ["d", "day", "days", "روز"], 86400.0, "86400"),
    u!(Time, "wk", ["wk", "week", "weeks", "هفته"], 604800.0, "604800"),
    u!(Time, "month", ["month", "months", "mo", "ماه"], 2629746.0, "2629746"),
    u!(Time, "yr", ["yr", "yrs", "year", "years", "سال"], 31556952.0, "31556952"),
    // Area (m²)
    u!(Area, "m²", ["m2", "m²", "sqm"], 1.0, "1"),
    u!(Area, "km²", ["km2", "km²"], 1e6, "1000000"),
    u!(Area, "cm²", ["cm2", "cm²"], 1e-4, "0.0001"),
    u!(Area, "ha", ["ha", "hectare", "hectares", "هکتار"], 1e4, "10000"),
    u!(Area, "acre", ["acre", "acres"], 4046.8564224, "4046.8564224"),
    u!(Area, "ft²", ["ft2", "ft²", "sqft"], 0.09290304, "0.09290304"),
    u!(Area, "mi²", ["mi2", "mi²"], 2589988.110336, "2589988.110336"),
    // Volume (L)
    u!(Volume, "L", ["l", "liter", "liters", "litre", "litres", "لیتر"], 1.0, "1"),
    u!(Volume, "mL", ["ml", "milliliter", "milliliters", "millilitre", "میلی‌لیتر"], 0.001, "0.001"),
    u!(Volume, "m³", ["m3", "m³"], 1000.0, "1000"),
    u!(Volume, "gal", ["gal", "gallon", "gallons"], 3.785411784, "3.785411784"),
    u!(Volume, "qt", ["qt", "quart", "quarts"], 0.946352946, "0.946352946"),
    u!(Volume, "pt", ["pt", "pint", "pints"], 0.473176473, "0.473176473"),
    u!(Volume, "cup", ["cup", "cups"], 0.2365882365, "0.2365882365"),
    u!(Volume, "fl oz", ["floz", "fluidounce"], 0.0295735295625, "0.0295735295625"),
    u!(Volume, "tbsp", ["tbsp", "tablespoon", "tablespoons"], 0.01478676478125, "0.01478676478125"),
    u!(Volume, "tsp", ["tsp", "teaspoon", "teaspoons"], 0.00492892159375, "0.00492892159375"),
    // Speed (m/s)
    u!(Speed, "m/s", ["m/s", "mps"], 1.0, "1"),
    u!(Speed, "km/h", ["km/h", "kmh", "kph"], 1.0 / 3.6, ""),
    u!(Speed, "mph", ["mph"], 0.44704, "0.44704"),
    u!(Speed, "kn", ["kn", "knot", "knots"], 1852.0 / 3600.0, ""),
    // Data (byte)
    u!(Data, "bit", ["bit", "bits", "b"], 0.125, "0.125"),
    u!(Data, "B", ["B", "byte", "bytes", "بایت"], 1.0, "1"),
    u!(Data, "KB", ["KB", "kB"], 1e3, "1000"),
    u!(Data, "MB", ["MB"], 1e6, "1000000"),
    u!(Data, "GB", ["GB"], 1e9, "1000000000"),
    u!(Data, "TB", ["TB"], 1e12, "1000000000000"),
    u!(Data, "KiB", ["KiB"], 1024.0, "1024"),
    u!(Data, "MiB", ["MiB"], 1048576.0, "1048576"),
    u!(Data, "GiB", ["GiB"], 1073741824.0, "1073741824"),
    u!(Data, "TiB", ["TiB"], 1099511627776.0, "1099511627776"),
    u!(Data, "Mb", ["Mb", "Mbit"], 125000.0, "125000"),
    u!(Data, "Gb", ["Gb", "Gbit"], 125000000.0, "125000000"),
    // Energy (J)
    u!(Energy, "J", ["j", "joule", "joules"], 1.0, "1"),
    u!(Energy, "kJ", ["kj", "kilojoule", "kilojoules"], 1000.0, "1000"),
    u!(Energy, "cal", ["cal", "calorie", "calories"], 4.184, "4.184"),
    u!(Energy, "kcal", ["kcal", "kilocalorie", "kilocalories"], 4184.0, "4184"),
    u!(Energy, "Wh", ["wh"], 3600.0, "3600"),
    u!(Energy, "kWh", ["kwh"], 3.6e6, "3600000"),
    // Power (W)
    u!(Power, "W", ["w", "watt", "watts"], 1.0, "1"),
    u!(Power, "kW", ["kw", "kilowatt", "kilowatts"], 1000.0, "1000"),
    u!(Power, "hp", ["hp", "horsepower"], 745.69987158227, "745.69987158227022"),
    // Pressure (Pa)
    u!(Pressure, "Pa", ["pa", "pascal"], 1.0, "1"),
    u!(Pressure, "kPa", ["kpa"], 1000.0, "1000"),
    u!(Pressure, "bar", ["bar"], 1e5, "100000"),
    u!(Pressure, "psi", ["psi"], 6894.757293168, "6894.757293168"),
    u!(Pressure, "atm", ["atm"], 101325.0, "101325"),
    // Angle (rad)
    u!(Angle, "rad", ["rad", "radian", "radians"], 1.0, "1"),
    u!(Angle, "°", ["deg", "degree", "degrees", "°", "درجه"], std::f64::consts::PI / 180.0, ""),
    // Temperature (K)
    Unit {
        dim: Dim::Temperature, symbol: "°C", names: &["c", "°c", "celsius", "سانتیگراد", "سلسیوس"], factor: 1.0, offset: 273.15, exact: "1"
    },
    Unit { dim: Dim::Temperature, symbol: "°F", names: &["f", "°f", "fahrenheit", "فارنهایت"], factor: 5.0 / 9.0, offset: 459.67, exact: "" },
    Unit { dim: Dim::Temperature, symbol: "K", names: &["k", "kelvin"], factor: 1.0, offset: 0.0, exact: "1" },
];

/// Finds a unit by name: exact case first (so `MB` ≠ `Mb`), then case-insensitive.
pub fn find(name: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.names.contains(&name)).or_else(|| {
        let l = name.to_lowercase();
        UNITS.iter().find(|u| u.names.iter().any(|n| n.to_lowercase() == l && !matches!(*n, "Mb" | "Gb" | "b")))
    })
}

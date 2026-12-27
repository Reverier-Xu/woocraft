//! Date/time utilities and matchers for calendar and date picker components.
//!
//! Provides Date enum for single-date and date-range selection, date matchers
//! for disabling specific dates (weekends, date ranges, custom rules), and
//! formatting utilities.

use gpui::SharedString;
use jiff::{ToSpan, ZonedDateTime, civil::Date as CivilDate};

/// Selected date value for calendar and date picker widgets.
///
/// Can represent a single date or a date range. Each variant can be empty (None
/// values), indicating no selection yet. Used for capturing user input in date
/// selection components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Date {
  /// Single date selection (None = no date selected).
  Single(Option<CivilDate>),
  /// Date range selection (start, end; either can be None = incomplete range).
  Range(Option<CivilDate>, Option<CivilDate>),
}

impl std::fmt::Display for Date {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Single(Some(date)) => write!(f, "{date}"),
      Self::Single(None) => write!(f, "nil"),
      Self::Range(Some(start), Some(end)) => write!(f, "{start} - {end}"),
      Self::Range(None, None) => write!(f, "nil"),
      Self::Range(Some(start), None) => write!(f, "{start} - nil"),
      Self::Range(None, Some(end)) => write!(f, "nil - {end}"),
    }
  }
}

impl From<CivilDate> for Date {
  fn from(date: CivilDate) -> Self {
    Self::Single(Some(date))
  }
}

impl From<(CivilDate, CivilDate)> for Date {
  fn from((start, end): (CivilDate, CivilDate)) -> Self {
    Self::Range(Some(start), Some(end))
  }
}

impl Date {
  /// Returns true if a date has been selected (not empty).
  pub fn is_some(&self) -> bool {
    matches!(self, Self::Single(Some(_)) | Self::Range(Some(_), _))
  }

  /// Returns true if the date is completely selected (single date or complete
  /// range).
  pub fn is_complete(&self) -> bool {
    matches!(self, Self::Single(Some(_)) | Self::Range(Some(_), Some(_)))
  }

  /// Returns the start date (single date or range start).
  pub fn start(&self) -> Option<CivilDate> {
    match self {
      Self::Single(Some(date)) => Some(*date),
      Self::Range(Some(start), _) => Some(*start),
      _ => None,
    }
  }

  /// Returns the end date (only for ranges; None for single dates).
  pub fn end(&self) -> Option<CivilDate> {
    match self {
      Self::Range(_, Some(end)) => Some(*end),
      _ => None,
    }
  }

  /// Formats the date using the provided strftime format string (jiff syntax).
  pub fn format(&self, format: &str) -> Option<SharedString> {
    match self {
      Self::Single(Some(date)) => Some(date.strftime(format).to_string().into()),
      Self::Range(Some(start), Some(end)) => {
        Some(format!("{} - {}", start.strftime(format), end.strftime(format)).into())
      }
      _ => None,
    }
  }

  /// Returns true if this is a single-date selection (not a range).
  pub fn is_single(&self) -> bool {
    matches!(self, Self::Single(_))
  }

  /// Checks if a value is one of the active endpoints (single date or range
  /// start/end).
  pub fn is_active(&self, value: &CivilDate) -> bool {
    let value = *value;
    match self {
      Self::Single(date) => Some(value) == *date,
      Self::Range(start, end) => Some(value) == *start || Some(value) == *end,
    }
  }

  /// Checks if a value falls within a selected range (returns false for single
  /// dates).
  pub fn is_in_range(&self, value: &CivilDate) -> bool {
    let value = *value;
    match self {
      Self::Range(Some(start), Some(end)) => value >= *start && value <= *end,
      _ => false,
    }
  }
}

/// Matcher rule for determining which dates should be disabled or highlighted.
///
/// Provides multiple matching strategies:
/// - DayOfWeek: Match by weekday (0=Sunday, 6=Saturday)
/// - Interval: Match dates outside [before, after]
/// - Range: Match dates inside [from, to]
/// - Custom: Match using a custom predicate
pub enum Matcher {
  /// Match weekdays by index from Sunday (0..=6).
  DayOfWeek(Vec<u32>),
  /// Match values outside of `[before, after]`.
  Interval {
    before: Option<CivilDate>,
    after: Option<CivilDate>,
  },
  /// Match values inside of `[from, to]`.
  Range {
    from: Option<CivilDate>,
    to: Option<CivilDate>,
  },
  /// Match values via custom predicate.
  Custom(Box<dyn Fn(&CivilDate) -> bool + Send + Sync>),
}

impl From<Vec<u32>> for Matcher {
  fn from(days: Vec<u32>) -> Self {
    Self::DayOfWeek(days)
  }
}

impl<F> From<F> for Matcher
where
  F: Fn(&CivilDate) -> bool + Send + Sync + 'static,
{
  fn from(f: F) -> Self {
    Self::Custom(Box::new(f))
  }
}

impl Matcher {
  pub fn interval(before: Option<CivilDate>, after: Option<CivilDate>) -> Self {
    Self::Interval { before, after }
  }

  pub fn range(from: Option<CivilDate>, to: Option<CivilDate>) -> Self {
    Self::Range { from, to }
  }

  pub fn custom<F>(f: F) -> Self
  where
    F: Fn(&CivilDate) -> bool + Send + Sync + 'static, {
    Self::Custom(Box::new(f))
  }

  pub fn is_match(&self, date: &Date) -> bool {
    let start = date.start();
    start.is_some_and(|day| self.matched(&day))
      || date
        .end()
        .is_some_and(|day| Some(day) != start && self.matched(&day))
  }

  pub fn matched(&self, date: &CivilDate) -> bool {
    match self {
      Self::DayOfWeek(days) => days.contains(&(date.weekday().to_sunday_zero_offset() as u32)),
      Self::Interval { before, after } => {
        let before_check = before.is_some_and(|before| date < &before);
        let after_check = after.is_some_and(|after| date > &after);
        before_check || after_check
      }
      Self::Range { from, to } => {
        let from_check = from.is_some_and(|from| date < &from);
        let to_check = to.is_some_and(|to| date > &to);
        !from_check && !to_check
      }
      Self::Custom(f) => f(date),
    }
  }
}

pub fn local_today() -> CivilDate {
  ZonedDateTime::now().date()
}

/// Build a Sunday-first month matrix, including adjacent month days.
///
/// Month numbers outside 1..=12 roll into neighboring years. Returns no rows
/// for a month outside Jiff's date domain. The usual five or six rows omit
/// unrepresentable padding dates in the first and last supported months.
pub fn month_days(year: i32, month: u32) -> Vec<Vec<CivilDate>> {
  month_cells(year, month)
    .into_iter()
    .map(|week| week.into_iter().flatten().collect())
    .collect()
}

/// Keep the weekday columns intact even where Jiff cannot represent a date.
pub(crate) fn month_cells(year: i32, month: u32) -> Vec<[Option<CivilDate>; 7]> {
  let offset = i64::from(month) - 1;
  let Ok(year) = i16::try_from(i64::from(year) + offset.div_euclid(12)) else {
    return Vec::new();
  };
  let Ok(first) = CivilDate::new(year, (offset.rem_euclid(12) + 1) as i8, 1) else {
    return Vec::new();
  };
  let leading = first.weekday().to_sunday_zero_offset() as usize;
  let weeks = (leading + first.days_in_month() as usize)
    .div_ceil(7)
    .max(5);
  (0..weeks)
    .map(|week| {
      std::array::from_fn(|weekday| {
        let day = (week * 7 + weekday) as i64 - leading as i64;
        first.checked_add(day.days()).ok()
      })
    })
    .collect()
}

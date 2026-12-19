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
    F: Fn(&CivilDate) -> bool + Send + Sync + 'static,
  {
    Self::Custom(Box::new(f))
  }

  pub fn is_match(&self, date: &Date) -> bool {
    match date {
      Date::Single(Some(date)) => self.matched(date),
      Date::Range(Some(start), Some(end)) => self.matched(start) || self.matched(end),
      _ => false,
    }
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

fn civil_date(year: i32, month: u32, day: u32) -> CivilDate {
  let year = i16::try_from(year).expect("year out of calendar range");
  let month = i8::try_from(month).expect("month out of calendar range");
  let day = i8::try_from(day).expect("day out of calendar range");
  CivilDate::new(year, month, day).expect("invalid calendar date")
}

/// Number of days in `month` of `year` (month must be in 1..=12).
fn days_in_month(year: i32, month: u32) -> u32 {
  civil_date(year, month, 1).days_in_month() as u32
}

/// Build a month matrix for calendar display, including adjacent month days.
///
/// Returns whole-week rows (Sunday-first): 5 weeks normally, 6 weeks when the
/// month starts late enough that 5 rows would truncate its last days.
pub fn month_days(year: i32, month: u32) -> Vec<Vec<CivilDate>> {
  let mut year = year;
  let mut month = month as i32;

  while month > 12 {
    month -= 12;
    year += 1;
  }
  while month < 1 {
    month += 12;
    year -= 1;
  }

  let month = month as u32;
  let date = civil_date(year, month, 1);
  let start_weekday = date.weekday().to_sunday_zero_offset() as i32;

  // Whole weeks needed to fit the leading offset plus every day of the month;
  // keep at least 5 weeks so the grid height stays stable across months.
  let weeks = ((start_weekday + days_in_month(year, month) as i32 + 6) / 7).max(5);

  let mut days = Vec::with_capacity(weeks as usize);
  for week in 0..weeks {
    let mut week_days = Vec::with_capacity(7);
    for weekday in 0..7 {
      let day = week * 7 + weekday - start_weekday;
      let current = date
        .checked_add((day as i64).days())
        .expect("invalid shifted day in calendar grid");
      week_days.push(current);
    }
    days.push(week_days);
  }

  days
}

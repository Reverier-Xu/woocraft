use gpui::SharedString;

#[derive(Clone, PartialEq, Debug)]
pub enum MaskToken {
  /// 0 Digit, equivalent to `[0]`
  // Digit0,
  /// Digit, equivalent to `[0-9]`
  Digit,
  /// Letter, equivalent to `[a-zA-Z]`
  Letter,
  /// Letter or digit, equivalent to `[a-zA-Z0-9]`
  LetterOrDigit,
  /// Separator
  Sep(char),
  /// Any character
  Any,
}

impl MaskToken {
  /// Check if the token is any character.
  pub fn is_any(&self) -> bool {
    matches!(self, MaskToken::Any)
  }

  /// Check if the token is a match for the given character.
  fn is_match(&self, ch: char) -> bool {
    match self {
      MaskToken::Digit => ch.is_ascii_digit(),
      MaskToken::Letter => ch.is_ascii_alphabetic(),
      MaskToken::LetterOrDigit => ch.is_ascii_alphanumeric(),
      MaskToken::Any => true,
      MaskToken::Sep(c) => *c == ch,
    }
  }

  /// Is the token a separator (Can be ignored)
  fn is_sep(&self) -> bool {
    matches!(self, MaskToken::Sep(_))
  }

  /// Check if the token is a number.
  pub fn is_number(&self) -> bool {
    matches!(self, MaskToken::Digit)
  }

  pub fn placeholder(&self) -> char {
    match self {
      MaskToken::Sep(c) => *c,
      _ => '_',
    }
  }

  fn unmask_char(&self, ch: char) -> Option<char> {
    match self {
      MaskToken::Digit => Some(ch),
      MaskToken::Letter => Some(ch),
      MaskToken::LetterOrDigit => Some(ch),
      MaskToken::Any => Some(ch),
      _ => None,
    }
  }
}

/// Consume one input character and emit any omitted separators before it.
/// Only a separator can be skipped. A character already known to be data
/// (from an old slot) must not be mistaken for a separator at its new slot.
fn consume_slot<'a>(
  tokens: &mut &'a [MaskToken], ch: char, allow_separator: bool, mut emit: impl FnMut(char),
) -> Option<&'a MaskToken> {
  loop {
    let (token, rest) = tokens.split_first()?;
    *tokens = rest;
    if let MaskToken::Sep(separator) = token {
      emit(*separator);
      if !allow_separator || *separator != ch {
        continue;
      }
    } else if token.is_match(ch) {
      emit(ch);
    } else {
      return None;
    }
    return Some(token);
  }
}

#[derive(Clone, Default)]
pub enum MaskPattern {
  #[default]
  None,
  Pattern {
    pattern: SharedString,
    tokens: Vec<MaskToken>,
  },
  Number {
    /// Group separator, e.g. "," or " "
    separator: Option<char>,
    /// Number of fraction digits, e.g. 2 for 123.45
    fraction: Option<usize>,
  },
}

impl From<&str> for MaskPattern {
  fn from(pattern: &str) -> Self {
    Self::new(pattern)
  }
}

impl MaskPattern {
  /// Create a new mask pattern
  ///
  /// - `9` - Digit
  /// - `A` - Letter
  /// - `#` - Letter or Digit
  /// - `*` - Any character
  /// - other characters - Separator
  ///
  /// For example:
  ///
  /// - `(999)999-9999` - US phone number: (123)456-7890
  /// - `99999-9999` - ZIP code: 12345-6789
  /// - `AAAA-99-####` - Custom pattern: ABCD-12-3AB4
  /// - `*999*` - Custom pattern: `(123)` or `[123]`
  pub fn new(pattern: &str) -> Self {
    let tokens = pattern
      .chars()
      .map(|ch| match ch {
        // '0' => MaskToken::Digit0,
        '9' => MaskToken::Digit,
        'A' => MaskToken::Letter,
        '#' => MaskToken::LetterOrDigit,
        '*' => MaskToken::Any,
        _ => MaskToken::Sep(ch),
      })
      .collect();

    Self::Pattern {
      pattern: pattern.to_owned().into(),
      tokens,
    }
  }

  /// Create a new mask pattern with group separator, e.g. "," or " "
  pub fn number(sep: Option<char>) -> Self {
    Self::Number {
      separator: sep,
      fraction: None,
    }
  }

  pub fn placeholder(&self) -> Option<String> {
    match self {
      Self::Pattern { tokens, .. } => {
        Some(tokens.iter().map(|token| token.placeholder()).collect())
      }
      Self::Number { .. } => None,
      Self::None => None,
    }
  }

  /// Return true if the mask pattern is None or no any pattern.
  pub fn is_none(&self) -> bool {
    match self {
      Self::Pattern { tokens, .. } => tokens.is_empty(),
      Self::Number { .. } => false,
      Self::None => true,
    }
  }

  /// Check is the mask text is valid.
  ///
  /// If the mask pattern is None, always return true.
  pub fn is_valid(&self, mask_text: &str) -> bool {
    if self.is_none() {
      return true;
    }

    match self {
      Self::Pattern { tokens, .. } => {
        let mut slots = tokens.as_slice();
        mask_text
          .chars()
          .all(|ch| consume_slot(&mut slots, ch, true, |_| {}).is_some())
      }
      Self::Number { separator, .. } => {
        if mask_text.is_empty() {
          return true;
        }

        // check if the text is valid number
        let mut parts = mask_text.split('.');
        let int_part = parts.next().unwrap_or("");
        let frac_part = parts.next();

        if int_part.is_empty() || parts.next().is_some() {
          return false;
        }

        let sign_positions: Vec<usize> = int_part
          .chars()
          .enumerate()
          .filter_map(|(i, ch)| match is_sign(&ch) {
            true => Some(i),
            false => None,
          })
          .collect();

        // only one sign is valid
        // sign is only valid at the beginning of the string
        if sign_positions.len() > 1 || sign_positions.first() > Some(&0) {
          return false;
        }

        // check if the integer part is valid
        if !int_part
          .chars()
          .enumerate()
          .all(|(i, ch)| ch.is_ascii_digit() || is_sign(&ch) && i == 0 || Some(ch) == *separator)
        {
          return false;
        }

        // check if the fraction part is valid
        if let Some(frac) = frac_part
          && !frac
            .chars()
            .all(|ch| ch.is_ascii_digit() || Some(ch) == *separator)
        {
          return false;
        }

        true
      }
      Self::None => true,
    }
  }

  /// Check if valid input char at the given position.
  pub fn is_valid_at(&self, ch: char, pos: usize) -> bool {
    if self.is_none() {
      return true;
    }

    match self {
      Self::Pattern { tokens, .. } => {
        let mut slots = tokens.get(pos..).unwrap_or_default();
        consume_slot(&mut slots, ch, true, |_| {}).is_some()
      }
      Self::Number { .. } => true,
      Self::None => true,
    }
  }

  /// Format the text according to the mask pattern
  ///
  /// For example:
  ///
  /// - pattern: (999)999-999
  /// - text: 123456789
  /// - mask_text: (123)456-789
  pub fn mask(&self, text: &str) -> SharedString {
    if self.is_none() {
      return text.to_owned().into();
    }

    match self {
      Self::Number {
        separator,
        fraction,
      } => {
        if let Some(sep) = *separator {
          // Remove the existing group separator
          let text = text.replace(sep, "");

          let mut parts = text.split('.');
          let int_part = parts.next().unwrap_or("");

          // Limit the fraction part to the given range, if not enough, pad with
          // 0
          let frac_part = parts.next().map(|part| {
            part
              .chars()
              .take(fraction.unwrap_or(usize::MAX))
              .collect::<String>()
          });

          // Reverse the integer part for easier grouping
          let mut chars: Vec<char> = int_part.chars().rev().collect();

          // Removing the sign from formatting to avoid cases such as: -,123
          let maybe_signed = chars.iter().position(is_sign).map(|pos| chars.remove(pos));

          let mut result = String::new();
          for (i, ch) in chars.iter().enumerate() {
            if i > 0 && i % 3 == 0 {
              result.push(sep);
            }
            result.push(*ch);
          }
          let int_with_sep: String = result.chars().rev().collect();

          let final_str = if let Some(frac) = frac_part {
            if fraction == &Some(0) {
              int_with_sep
            } else {
              format!("{}.{}", int_with_sep, frac)
            }
          } else {
            int_with_sep
          };

          let final_str = if let Some(sign) = maybe_signed {
            format!("{}{}", sign, final_str)
          } else {
            final_str
          };

          return final_str.into();
        }

        text.to_owned().into()
      }
      Self::Pattern { tokens, .. } => {
        let mut result = String::new();
        let mut slots = tokens.as_slice();
        for ch in text.chars() {
          if consume_slot(&mut slots, ch, true, |c| result.push(c)).is_none() {
            break;
          }
        }
        result.into()
      }
      Self::None => text.to_owned().into(),
    }
  }

  /// Reflow the untouched suffix from its original slots. For example, deleting
  /// the first digit of `12-34` moves `234`, not the old separator, into
  /// `99-99`.
  pub(super) fn mask_edit(
    &self, before_suffix: impl Iterator<Item = char>, pending: &str, caret: usize,
  ) -> Option<SharedString> {
    let Self::Pattern { tokens, .. } = self else {
      return self.is_valid(pending).then(|| self.mask(pending));
    };

    let mut result = String::new();
    let mut slots = tokens.as_slice();
    for ch in pending[..caret].chars() {
      consume_slot(&mut slots, ch, true, |c| result.push(c))?;
    }
    if caret < pending.len() {
      let mut original = tokens.as_slice();
      for ch in before_suffix {
        if consume_slot(&mut original, ch, true, |_| {}).is_none() {
          // A default value or a newly installed mask can leave invalid old
          // slots. An edit that repairs them needs no old-to-new mapping.
          return self.is_valid(pending).then(|| self.mask(pending));
        }
      }
      let shifted = original.len() != slots.len();
      for ch in pending[caret..].chars() {
        if shifted && consume_slot(&mut original, ch, true, |_| {})?.is_sep() {
          continue;
        }
        consume_slot(&mut slots, ch, !shifted, |c| result.push(c))?;
      }
    }
    Some(result.into())
  }

  /// Extract original text from masked text
  pub fn unmask(&self, mask_text: &str) -> String {
    match self {
      Self::Number { separator, .. } => {
        if let Some(sep) = *separator {
          let mut result = String::new();
          for ch in mask_text.chars() {
            if ch == sep {
              continue;
            }
            result.push(ch);
          }

          if result.contains('.') {
            let trimmed_len = result.trim_end_matches('0').len();
            result.truncate(trimmed_len);
          }
          return result;
        }

        mask_text.to_owned()
      }
      Self::Pattern { tokens, .. } => {
        let mut result = String::new();
        let mask_text_chars: Vec<char> = mask_text.chars().collect();
        for (text_index, token) in tokens.iter().enumerate() {
          if text_index >= mask_text_chars.len() {
            break;
          }
          let ch = mask_text_chars[text_index];
          let unmask_ch = token.unmask_char(ch);
          if let Some(ch) = unmask_ch {
            result.push(ch);
          }
        }
        result
      }
      Self::None => mask_text.to_owned(),
    }
  }
}

#[inline]
fn is_sign(ch: &char) -> bool {
  matches!(ch, '+' | '-')
}

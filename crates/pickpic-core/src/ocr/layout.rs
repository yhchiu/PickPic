//! Puts pieces of text into the order in which they are read.

/// A piece of text on one line.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    /// Left, top, right and bottom.
    pub area: [f32; 4],
    pub text: String,
}

impl Fragment {
    fn height(&self) -> f32 {
        self.area[3] - self.area[1]
    }

    fn middle(&self) -> f32 {
        (self.area[1] + self.area[3]) / 2.0
    }
}

/// Lines from top to bottom, with an empty one between paragraphs. Columns come
/// one after the other, but the cells of a table stay in their row.
pub fn compose(mut fragments: Vec<Fragment>) -> String {
    let size = median(fragments.iter().map(Fragment::height));
    fragments.sort_by(|a, b| a.area[0].total_cmp(&b.area[0]));
    let blocks = columns(fragments, size);
    let blocks: Vec<String> = blocks.into_iter().map(|block| paragraphs(&rows(block), size)).collect();
    blocks.join("\n\n")
}

fn median(values: impl Iterator<Item = f32>) -> f32 {
    let mut values: Vec<f32> = values.collect();
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or_default()
}

/// `fragments` come from left to right, and stay so.
fn columns(fragments: Vec<Fragment>, size: f32) -> Vec<Vec<Fragment>> {
    let mut end = f32::MIN;
    for i in 0..fragments.len() {
        let gap = fragments[i].area[0] - end;
        end = end.max(fragments[i].area[2]);
        if i > 0 && gap > 1.5 * size && !is_table(&fragments[..i], &fragments[i..], size) {
            let mut left = fragments;
            let right = left.split_off(i);
            let mut blocks = columns(left, size);
            blocks.extend(columns(right, size));
            return blocks;
        }
    }
    vec![fragments]
}

/// Whether most lines on one side continue on the other. So few that this could be
/// chance count as such, too.
fn is_table(left: &[Fragment], right: &[Fragment], size: f32) -> bool {
    let (few, many) = if left.len() < right.len() { (left, right) } else { (right, left) };
    let level = |a: &Fragment| many.iter().any(|b| (a.middle() - b.middle()).abs() < 0.2 * size);
    few.len() < 3 || few.iter().filter(|a| level(a)).count() * 2 > few.len()
}

struct Row {
    top: f32,
    bottom: f32,
    text: String,
}

fn rows(mut fragments: Vec<Fragment>) -> Vec<Row> {
    fragments.sort_by(|a, b| a.middle().total_cmp(&b.middle()));
    let mut rows: Vec<Vec<Fragment>> = Vec::new();
    for fragment in fragments {
        // Compared with the last piece, since a line may be slightly inclined.
        let same = rows.last().and_then(|row| row.last()).is_some_and(|last| {
            let overlap = last.area[3].min(fragment.area[3]) - last.area[1].max(fragment.area[1]);
            overlap > 0.5 * last.height().min(fragment.height())
        });
        match rows.last_mut().filter(|_| same) {
            Some(row) => row.push(fragment),
            None => rows.push(vec![fragment]),
        }
    }
    rows.into_iter().map(row).collect()
}

fn row(mut fragments: Vec<Fragment>) -> Row {
    fragments.sort_by(|a, b| a.area[0].total_cmp(&b.area[0]));
    let mut text = String::new();
    let mut end = 0.0;
    for fragment in &fragments {
        if !text.is_empty() {
            let gap = fragment.area[0] - end;
            text.push_str(if gap > 2.0 * fragment.height() { "\t" } else { between(&text, &fragment.text) });
        }
        text.push_str(&fragment.text);
        end = fragment.area[2];
    }
    let edge = |i: usize| median(fragments.iter().map(|f| f.area[i]));
    Row { top: edge(1), bottom: edge(3), text }
}

fn paragraphs(rows: &[Row], size: f32) -> String {
    let gaps: Vec<f32> = rows.windows(2).map(|pair| pair[1].top - pair[0].bottom).collect();
    // Most lines are inside of paragraphs.
    let mut sorted = gaps.clone();
    sorted.sort_by(f32::total_cmp);
    let usual = if sorted.len() < 2 { 0.0 } else { sorted[(sorted.len() - 1) / 4].max(0.0) };
    let mut text = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            text.push_str(if gaps[i - 1] > usual + 0.6 * size { "\n\n" } else { "\n" });
        }
        text.push_str(&row.text);
    }
    text
}

/// Joins lines that were only broken for want of room.
pub fn on_one_line(text: &str) -> String {
    let mut joined = String::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let small = line.starts_with(char::is_lowercase);
        if joined.ends_with('-') && small && joined.chars().rev().nth(1).is_some_and(char::is_alphabetic) {
            joined.pop();
        } else if !joined.is_empty() {
            joined.push_str(between(&joined, line));
        }
        joined.push_str(line);
    }
    joined
}

/// Chinese and Japanese are written without spaces.
fn between(before: &str, after: &str) -> &'static str {
    let dense = |c: Option<char>| c.is_some_and(is_dense);
    if dense(before.chars().next_back()) && dense(after.chars().next()) {
        ""
    } else {
        " "
    }
}

fn is_dense(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ff65}' | '\u{20000}'..='\u{3ffff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32, text: &str) -> Fragment {
        // Letters of 10 by 20.
        Fragment { area: [x, y, x + 10.0 * text.chars().count() as f32, y + 20.0], text: text.to_owned() }
    }

    #[test]
    fn pieces_on_a_line_are_joined_and_lines_kept() {
        let found = vec![at(0.0, 26.0, "second"), at(66.0, 1.0, "line"), at(0.0, 0.0, "first"), at(200.0, 27.0, "far")];
        assert_eq!(compose(found), "first line\nsecond\tfar");
        assert_eq!(compose(Vec::new()), "");
        let chinese = vec![at(0.0, 0.0, "選取"), at(25.0, 0.0, "區域"), at(50.0, 0.0, "A")];
        assert_eq!(compose(chinese), "選取區域 A");
    }

    #[test]
    fn wide_gaps_separate_paragraphs() {
        let ys = [0.0, 25.0, 50.0, 100.0, 125.0];
        let found = ys.iter().enumerate().map(|(i, y)| at(0.0, *y, ["a", "b", "c", "d", "e"][i])).collect();
        assert_eq!(compose(found), "a\nb\nc\n\nd\ne");
    }

    #[test]
    fn columns_are_read_one_after_the_other_but_tables_by_row() {
        let column = |x: f32, y: f32, texts: [&str; 3]| {
            texts
                .map(|t| t.to_owned())
                .into_iter()
                .enumerate()
                .map(move |(i, t)| at(x, y + 25.0 * i as f32, &t))
                .collect::<Vec<_>>()
        };
        let beside = |y| [column(0.0, 0.0, ["a1", "a2", "a3"]), column(300.0, y, ["b1", "b2", "b3"])].concat();
        assert_eq!(compose(beside(11.0)), "a1\na2\na3\n\nb1\nb2\nb3");
        assert_eq!(compose(beside(1.0)), "a1\tb1\na2\tb2\na3\tb3");
    }

    #[test]
    fn lines_can_be_joined() {
        assert_eq!(on_one_line("Broken lines\nof a para-\ngraph.\n\nNext"), "Broken lines of a paragraph. Next");
        assert_eq!(on_one_line("選取區域後，\n可以標註\nin PickPic\n"), "選取區域後，可以標註 in PickPic");
        assert_eq!(on_one_line("2020 -\nnow"), "2020 - now");
    }
}

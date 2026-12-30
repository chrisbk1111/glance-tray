//! 자리 계산. 창은 건드리지 않고 좌표만 다룬다. 창을 읽고 옮기는 일은 desk.rs가 한다.

/// 화면 좌표의 네모 (오른쪽·아래 끝은 포함하지 않는다)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

/// 작은 버튼을 쓰는 가로 작업 표시줄에서는 높이만 줄인다. 세로줄에는 붙이지 않는다.
pub fn tray_height(bar: Area, scale: f64) -> Option<i32> {
    let height = bar.b - bar.t;
    if bar.r - bar.l < height || height < (28.0 * scale).round() as i32 {
        return None;
    }
    Some(height.min((crate::PILL_H * scale).round() as i32))
}

/// 붙일 공간이 없으면 작업 표시줄 쪽의 작업 영역 모서리에 둔다.
pub fn beside_bar(bar: Area, work: Area, w: i32, h: i32, gap: i32, nudge: i32) -> (i32, i32) {
    let vertical = bar.r - bar.l < bar.b - bar.t;
    let left = vertical && bar.l + bar.r < work.l + work.r;
    let top = !vertical && bar.t + bar.b < work.t + work.b;
    let x = if left { work.l + gap } else { work.r - w - gap };
    let y = if top { work.t + gap } else { work.b - h - gap };
    fit_into(x + nudge, y, w, h, work)
}

/// 자동으로 숨는 작업 표시줄은 작업 영역에서 빠지지 않는다. 올라왔을 때 가리지 않게 그 두께만큼 비운 작업 영역.
pub fn clear_of(bar: Area, full: Area, work: Area) -> Area {
    let (w, h) = (bar.r - bar.l, bar.b - bar.t);
    let mut out = work;
    match (w < h, if w < h { bar.l + bar.r < full.l + full.r } else { bar.t + bar.b < full.t + full.b }) {
        (true, true) => out.l = out.l.max(full.l + w),
        (true, false) => out.r = out.r.min(full.r - w),
        (false, true) => out.t = out.t.max(full.t + h),
        (false, false) => out.b = out.b.min(full.b - h),
    }
    out
}

/// 상태창이 설 자리를 고르는 조건. 좌표는 모두 작업 표시줄 왼쪽 끝 기준.
pub struct Row<'a> {
    /// 아무도 없을 때의 왼쪽 끝 (좌우 미세 조정을 더한 값). 이 자리의 오른쪽 끝을 넘어가지 않는다.
    pub natural: i32,
    pub width: i32,
    /// 이보다 좁으면 아이콘, 제목, 재생 버튼이 온전히 들어가지 않는다
    pub least: i32,
    /// 다른 것과 띄울 간격
    pub gap: i32,
    /// 이만큼도 나아지지 않으면 옮기지 않는다
    pub slack: i32,
    /// 시작 버튼의 왼쪽 끝. 그보다 왼쪽의 빈 곳에서는 왼쪽에 붙어, 앱을 열고 닫을 때 움직이는 시작 버튼에 밀리지 않는다.
    pub start: i32,
    /// 다른 프로그램의 창, 앱 버튼, 위젯 버튼 등이 차지한 (왼쪽 끝, 오른쪽 끝)
    pub taken: &'a [(i32, i32)],
}

/// 작업 표시줄 안의 자리
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub x: i32,
    pub w: i32,
}

impl Row<'_> {
    fn home(&self) -> Spot {
        Spot { x: self.natural, w: self.width }
    }

    fn free(&self, s: Spot) -> bool {
        s.x >= 0
            && s.x + s.w <= self.natural + self.width
            && !self.taken.iter().any(|&(l, r)| l < s.x + s.w + self.gap && r > s.x - self.gap)
    }
}

/// 가장 좋은 자리: 원래 자리 → 온전한 크기로 들어가는 가장 오른쪽 빈 곳 → 가장 넓은 빈 곳에 맞춘 좁은 상태창.
/// 어디에도 들어가지 않으면 None.
pub fn spot(row: &Row) -> Option<Spot> {
    if row.free(row.home()) {
        return Some(row.home());
    }
    let mut taken = row.taken.to_vec();
    taken.sort();
    let end = row.natural + row.width;
    let mut from = row.gap;
    let mut holes = Vec::new();
    for (l, r) in taken {
        holes.push((from, (l - row.gap).min(end)));
        from = from.max(r + row.gap);
    }
    holes.push((from, end));
    let size = |&(l, r): &(i32, i32)| r - l;
    let widest = holes.iter().map(size).max().unwrap_or(0).min(row.width);
    // 온전한 크기가 들어가면 그런 곳 중 가장 오른쪽, 아니면 가장 넓은 곳(비슷하면 오른쪽)
    let enough = if widest == row.width { row.width } else { row.least.max(widest - row.slack) };
    let hole = holes.iter().rev().find(|h| size(h) >= enough)?;
    let w = size(hole).min(row.width);
    Some(Spot { x: if hole.1 <= row.start { hole.0 } else { hole.1 - w }, w })
}

/// 지금 앉은 자리. 겹치면 바로 비키고, 더 나은 자리로는 한동안 계속 비어 있을 때만 옮긴다.
#[derive(Default)]
pub struct Seat {
    at: Option<Spot>,
    /// 지난번의 원래 자리와 폭. 아직 앉은 적이 없으면 None
    home: Option<Spot>,
    /// 더 나은 자리가 비기 시작한 때
    better: Option<i64>,
    /// 더 나은 자리로 옮긴 때
    moved: Option<i64>,
    /// 기다리는 시간을 몇 번 두 배로 늘렸는지
    pushed: u32,
}

/// 더 나은 자리가 이만큼 계속 비어 있으면 옮긴다. 창 하나가 다시 만들어지는 동안 튀지 않을 만큼만 기다린다.
const CALM_MS: i64 = 120;
/// 옮긴 지 이만큼 안에 다시 밀려나면, 앱을 잇달아 여닫는 중이거나 우리를 피해 움직이는 프로그램과 서로 미는 것일 수 있다.
/// 다음에는 AGAIN_MS, 그다음부터는 두 배씩 더 기다린다.
const PUSHED_MS: i64 = 10_000;
const AGAIN_MS: i64 = 1500;
const CALM_MAX_MS: i64 = 300_000;

impl Seat {
    /// 지금 있을 자리. None이면 작업 표시줄에 자리가 없다.
    pub fn settle(&mut self, now: i64, row: &Row) -> Option<Spot> {
        let (best, home) = (spot(row), row.home());
        let old = self.home.replace(home);
        // 처음이거나 배율이 바뀌었을 때, 그리고 원래 자리에 있는데 알림 영역의 폭이 바뀌었을 때는 바로 따라간다
        if old.is_none_or(|h| h.w != row.width) || (self.at == old && best == Some(home)) {
            (self.at, self.better) = (best, None);
            return best;
        }
        if self.at.is_some_and(|s| !row.free(s)) {
            match self.moved.take() {
                Some(t) if now - t < PUSHED_MS => self.pushed += 1,
                Some(_) => self.pushed = 0,
                None => {}
            }
            (self.at, self.better) = (best, None);
            return best;
        }
        let better = match (best, self.at) {
            (Some(b), Some(a)) => b != a && (b == home || b.w >= a.w + row.slack || (b.w == a.w && (b.x - a.x).abs() > row.slack)),
            (b, _) => b.is_some(),
        };
        if !better {
            self.better = None;
        } else if now - *self.better.get_or_insert(now) >= self.calm() {
            (self.at, self.better, self.moved) = (best, None, Some(now));
        }
        self.at
    }

    fn calm(&self) -> i64 {
        if self.pushed == 0 { CALM_MS } else { (AGAIN_MS << (self.pushed - 1).min(8)).min(CALM_MAX_MS) }
    }

    /// 더 나은 자리를 지켜보는 중이면, 다시 봐야 할 때까지 남은 시간
    pub fn due(&self, now: i64) -> Option<i64> {
        self.better.map(|t| (t + self.calm() - now).max(0))
    }
}

/// 겹치거나 거의 붙어 있는 것들을 한 덩어리로 합친다
pub fn spans(mut parts: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    parts.retain(|p| p.1 > p.0);
    parts.sort();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (l, r) in parts {
        match out.last_mut() {
            Some(last) if l <= last.1 + 2 => last.1 = last.1.max(r),
            _ => out.push((l, r)),
        }
    }
    out
}

/// 작업 표시줄 화면에서 읽은 것들(시작, 앱 버튼, 위젯 버튼 등)이 차지한 자리.
/// 전체를 감싼 틀과 알림 영역(tray부터 오른쪽)은 뺀다.
pub fn drawn(items: &[(i32, i32)], bar_w: i32, tray: i32, gap: i32) -> Vec<(i32, i32)> {
    spans(items.iter().copied().filter(|&(l, r)| r > 0 && l < tray - gap && (r - l) * 2 <= bar_w).collect())
}

/// 구형 작업 표시줄의 앱 버튼 목록(list)에서 읽은 것들 중 자리를 차지하는 것.
/// 목록을 거의 다 덮으면서 그 안에 더 좁은 것이 있으면 버튼이 아니라 감싼 틀이다. 틀인지 모르면 비켜 가는 쪽을 고른다.
pub fn listed(items: &[(i32, i32)], list: (i32, i32)) -> Vec<(i32, i32)> {
    let wide = |i: &(i32, i32)| (i.1 - i.0) * 10 >= (list.1 - list.0) * 9;
    let frame = |i: &(i32, i32)| wide(i) && items.iter().any(|o| !wide(o) && i.0 <= o.0 && o.1 <= i.1);
    let mut out: Vec<_> = items.iter().copied().filter(|i| i.1 > i.0 && !frame(i)).collect();
    out.sort();
    out.dedup();
    out
}

/// 전에 있던 것 중 이번에 (일부라도) 없어진 것이 있는지
pub fn lost(old: &[(i32, i32)], new: &[(i32, i32)]) -> bool {
    let new = spans(new.to_vec());
    old.iter().any(|o| !new.iter().any(|n| n.0 <= o.0 && o.1 <= n.1))
}

/// 작업 표시줄에서 본 창 하나. rect는 작업 표시줄 왼쪽 위 기준.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub rect: Area,
    /// 작업 표시줄의 자식 창인지 (아니면 떠 있는 최상위 창)
    pub child: bool,
    pub topmost: bool,
    /// 완전히 투명하게 해 둔 창
    pub faded: bool,
    /// 메뉴나 툴팁
    pub popup: bool,
    /// 창 모양(영역)을 잘라 둔 창. 넓어도 보이는 부분을 안다.
    pub cut: bool,
}

/// 작업 표시줄에 자리를 잡은 창인지. 작업 표시줄을 절반 넘게 덮는 창은 대개 투명해서, 어디에 그렸는지 알 수 없으면 뺀다.
pub fn takes_room(w: &Seen, bar_w: i32, bar_h: i32) -> bool {
    let (width, height) = (w.rect.r - w.rect.l, w.rect.b - w.rect.t);
    let inside = w.rect.b.min(bar_h) - w.rect.t.max(0);
    if width < 4 || height < 4 || inside <= 0 || (width * 2 > bar_w && !w.cut) || w.faded || w.popup {
        return false;
    }
    // 떠 있는 창은 작업 표시줄 위에 올려 둔 것만. 큰 창이 걸쳤거나 작업 표시줄에 가려지는 창은 아니다.
    w.child || (w.topmost && height * 2 <= bar_h * 3 && inside * 2 >= height)
}

/// 자리를 차지하던 창이 이번에 보이지 않을 때, 그 창에 직접 물어본 결과
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// 없어졌거나, 숨었거나, 작업 표시줄을 떠났다
    Gone,
    /// 그 자리에 있지만 투명해졌거나 가려졌다. 잠깐 그런 것일 수 있다.
    Faint,
    /// 그대로 있다. 목록을 읽다가 놓쳤을 뿐이다.
    Here,
}

/// 피할 창들의 목록. 잠깐 떴다 사라지는 창에는 반응하지 않고, 떠난 것이 확실하지 않은 창의 자리는 계속 비워 둔다.
#[derive(Default)]
pub struct Guests(Vec<Guest>);

struct Guest {
    id: isize,
    at: (i32, i32),
    since: i64,
    last: i64,
    settled: bool,
}

/// 떠 있는 창은 이만큼 계속 보여야 자리를 잡은 것으로 본다
const STEADY_MS: i64 = 150;
/// 투명해지거나 가려진 창의 자리를 비워 두는 시간
const FAINT_MS: i64 = 1000;

impl Guests {
    /// seen: (창, 자리, 자식 창인지). 자식 창은 바로 믿는다. fate: 보이지 않는 창이 어떻게 됐는지 알아보는 방법
    pub fn update(&mut self, now: i64, seen: &[(isize, (i32, i32), bool)], fate: impl Fn(isize) -> Fate) -> Vec<(i32, i32)> {
        for &(id, at, child) in seen {
            match self.0.iter_mut().find(|g| g.id == id) {
                Some(g) => {
                    g.at = at;
                    g.settled |= now - g.since >= STEADY_MS;
                }
                None => self.0.push(Guest { id, at, since: now, last: now, settled: child }),
            }
        }
        self.0.retain_mut(|g| {
            let fate = if seen.iter().any(|s| s.0 == g.id) { Fate::Here } else if g.settled { fate(g.id) } else { Fate::Gone };
            if fate == Fate::Here {
                g.last = now;
            }
            fate != Fate::Gone && now - g.last < FAINT_MS
        });
        self.0.iter().filter(|g| g.settled).map(|g| g.at).collect()
    }

    pub fn ids(&self) -> impl Iterator<Item = isize> {
        self.0.iter().map(|g| g.id)
    }

    /// 곧 다시 봐야 하는지: 자리를 잡는 중이거나 떠나는 중인 창이 있다
    pub fn due(&self, now: i64) -> bool {
        self.0.iter().any(|g| !g.settled || g.last != now)
    }
}

/// 작업 표시줄 화면을 새로 읽은 결과를 믿을지. 전에 있던 시작 버튼까지 없으면, 화면을 다시 만드는 중이라 덜 읽힌 것이다.
pub fn whole(had_start: bool, has_start: bool) -> bool {
    has_start || !had_start
}

/// 상태창의 양 끝이 새 자리로 미끄러지는 움직임. 화면(index.html)의 glide와 같은 스프링(SP_SIZE)이다.
/// 그림은 화면이 그리고, 여기서는 창에서 보이고 눌리는 부분이 그 그림을 따라가게 한다.
#[derive(Default)]
pub struct Glide {
    /// 왼쪽 끝, 오른쪽 끝: (자리, 빠르기, 갈 자리)
    edges: [(f64, f64, f64); 2],
    /// 지나온 자리: (때, 왼쪽 끝, 오른쪽 끝)
    trail: std::collections::VecDeque<(f64, f64, f64)>,
    now: f64,
}

pub const STIFF: f64 = 380.0;
pub const DAMP: f64 = 36.0;
/// 화면이 이만큼 늦거나 빨라도 그림이 잘리지 않게 한다 (ms)
const LATE_MS: f64 = 120.0;
const EARLY_MS: f64 = 40.0;

impl Glide {
    pub fn set(&mut self, l: i32, r: i32) {
        self.edges = [(l as f64, 0.0, l as f64), (r as f64, 0.0, r as f64)];
        self.trail.clear();
    }

    /// 새 자리로. 움직이던 중이면 지금 자리와 빠르기에서 이어 간다.
    pub fn to(&mut self, l: i32, r: i32) {
        self.trail.push_back((self.now, self.edges[0].0, self.edges[1].0));
        (self.edges[0].2, self.edges[1].2) = (l as f64, r as f64);
    }

    fn after(&self, ms: f64) -> [(f64, f64, f64); 2] {
        self.edges.map(|(mut x, mut v, to)| {
            for _ in 0..ms.ceil() as usize {
                let dt = ms / ms.ceil() / 1000.0;
                v += (-STIFF * (x - to) - DAMP * v) * dt;
                x += v * dt;
            }
            if (x - to).abs() < 0.3 && v.abs() < 20.0 { (to, 0.0, to) } else { (x, v, to) }
        })
    }

    pub fn step(&mut self, ms: f64) {
        self.edges = self.after(ms);
        self.now += ms;
        self.trail.push_back((self.now, self.edges[0].0, self.edges[1].0));
        while self.trail.front().is_some_and(|t| t.0 < self.now - LATE_MS) {
            self.trail.pop_front();
        }
    }

    pub fn at(&self) -> (i32, i32) {
        (self.edges[0].0.round() as i32, self.edges[1].0.round() as i32)
    }

    /// 다 움직였고, 화면이 늦더라도 따라왔을 때
    pub fn done(&self) -> bool {
        let at = (self.edges[0].2, self.edges[1].2);
        self.edges.iter().all(|e| e.0 == e.2) && self.trail.iter().all(|t| (t.1, t.2) == at)
    }

    /// 화면이 지금 그리고 있을 수 있는 자리를 모두 덮는 (왼쪽 끝, 오른쪽 끝)
    pub fn cover(&self) -> (i32, i32) {
        let ahead = self.after(EARLY_MS);
        let all = self.trail.iter().map(|t| (t.1, t.2)).chain([(self.edges[0].0, self.edges[1].0), (ahead[0].0, ahead[1].0)]);
        let (l, r) = all.fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        (l.floor() as i32 - 1, r.ceil() as i32 + 1)
    }
}

/// 새 자리로 가는 길을 다른 것이 막고 있는지. 막혀 있으면 그 위로 지나가지 않고 사라졌다가 나타난다.
pub fn blocked(from: (i32, i32), to: (i32, i32), taken: &[(i32, i32)]) -> bool {
    let between = if from.1 <= to.0 { (from.1, to.0) } else if to.1 <= from.0 { (to.1, from.0) } else { return false };
    taken.iter().any(|&(l, r)| l < between.1 && r > between.0)
}

/// 창을 화면 안(work)으로 들인 왼쪽 위 좌표
pub fn fit_into(x: i32, y: i32, w: i32, h: i32, work: Area) -> (i32, i32) {
    (x.min(work.r - w).max(work.l), y.min(work.b - h).max(work.t))
}

/// 패널을 아래로 열지. above·below는 상태창 위아래에 남은 높이, need는 필요한 높이, now는 이미 열려 있는 방향(true = 아래).
pub fn opens_below(above: f64, below: f64, need: f64, now: Option<bool>) -> bool {
    let keep = now.unwrap_or(false);
    let (here, there) = if keep { (below, above) } else { (above, below) };
    if here >= need || here >= there { keep } else { !keep }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 3840px 화면(배율 200%)에서 잰 값: 알림 영역이 3092에서 시작하고 상태창은 2516~3076에 선다.
    const NATURAL: i32 = 2516;
    const W: i32 = 560;
    fn row(taken: &[(i32, i32)]) -> Row<'_> {
        Row { natural: NATURAL, width: W, least: 248, gap: 16, slack: 80, start: 0, taken }
    }
    fn full(x: i32) -> Option<Spot> {
        Some(Spot { x, w: W })
    }

    /// 아무렇게나 놓인 것들 사이에서도 겹치지 않고, 들어갈 곳이 있으면 찾고, 가만히 두면 가장 좋은 자리에 멈춘다.
    #[test]
    fn never_overlaps_whatever_comes_and_goes() {
        let mut seed = 7u64;
        let mut rnd = |below: i32| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % below as u64) as i32
        };
        for _ in 0..300 {
            let (mut seat, mut now, mut taken, mut natural, start) = (Seat::default(), 0, vec![], NATURAL, rnd(2000));
            for _ in 0..40 {
                match rnd(5) {
                    0 => natural = 2200 + rnd(400),
                    1 if !taken.is_empty() => _ = taken.remove(rnd(taken.len() as i32) as usize),
                    2 => (),
                    _ => {
                        let l = rnd(3800);
                        taken.push((l, l + 4 + rnd(900)));
                    }
                }
                let row = Row { natural, start, ..row(&taken) };
                let best = spot(&row);
                // 한 칸씩 옮겨 가며 찾은 답과 견준다
                let fits = |w| (row.gap..=natural + W - w).any(|x| row.free(Spot { x, w }));
                assert_eq!(best.is_some(), fits(row.least), "{taken:?} {natural}");
                if let Some(b) = best {
                    assert!(row.free(b) && b.w >= row.least && (b.w == W || !fits(b.w + row.slack + 1)), "{b:?} {taken:?} {natural}");
                }
                now += rnd(400) as i64;
                let at = seat.settle(now, &row);
                assert!(at.is_none_or(|s| row.free(s)) && (at.is_some() || best.is_none() || seat.due(now).is_some()), "{at:?} {best:?} {taken:?}");
            }
            let row = Row { natural, start, ..row(&taken) };
            while let Some(wait) = seat.due(now) {
                now += wait.max(1);
                seat.settle(now, &row);
            }
            let (at, best) = (seat.settle(now, &row), spot(&row));
            assert_eq!(at.is_some(), best.is_some());
            if let (Some(a), Some(b)) = (at, best) {
                assert!(a == b || b != row.home() && b.w < a.w + row.slack, "{a:?} {b:?} {taken:?}");
            }
        }
    }

    #[test]
    fn stays_when_nothing_is_in_the_way() {
        assert_eq!(spot(&row(&[])), full(NATURAL));
        assert_eq!(spot(&row(&[(100, 900)])), full(NATURAL));
    }

    #[test]
    fn moves_left_of_a_window_beside_the_tray() {
        assert_eq!(spot(&row(&[(2578, 3084)])), full(2578 - 16 - W));
    }

    #[test]
    fn passes_every_window_in_the_way() {
        // 첫 창을 피한 자리에 또 다른 창이 있다. 순서와 상관없어야 한다.
        assert_eq!(spot(&row(&[(2578, 3084), (1700, 2100)])), full(1700 - 16 - W));
        assert_eq!(spot(&row(&[(1700, 2100), (2578, 3084)])), full(1700 - 16 - W));
    }

    #[test]
    fn keeps_the_gap_even_without_touching() {
        assert_eq!(spot(&row(&[(3080, 3090)])), full(3080 - 16 - W));
        assert_eq!(spot(&row(&[(3092, 3100)])), full(NATURAL));
    }

    /// 실제로 겹쳤던 배치: 앱 버튼 26개가 2398까지, Argus의 작업 표시줄 표시가 2805~3084.
    /// 예전에는 왼쪽에 자리가 없으면 원래 자리로 되돌아가 겹쳤다.
    #[test]
    fn argus_on_a_busy_taskbar() {
        let taken = [(0, 2398), (2805, 3084)];
        let narrow = Some(Spot { x: 2414, w: 375 });
        assert_eq!(spot(&row(&taken)), narrow, "버튼과 Argus 사이에 좁게");
        // 상태창이 먼저 있고 Argus가 나중에 켜졌을 때 바로
        let mut seat = Seat::default();
        assert_eq!(seat.settle(0, &row(&taken[..1])), full(NATURAL));
        assert_eq!(seat.settle(480, &row(&taken)), narrow);
        // Argus가 먼저 있었을 때
        assert_eq!(Seat::default().settle(0, &row(&taken)), narrow);
        // Argus를 끄면 원래 자리로
        assert_eq!(seat.settle(2000, &row(&taken[..1])), narrow);
        assert_eq!(seat.due(2050), Some(70));
        assert_eq!(seat.settle(2120, &row(&taken[..1])), full(NATURAL));
        assert_eq!(seat.due(2120), None);
    }

    #[test]
    fn full_size_elsewhere_comes_before_a_narrow_one() {
        // 가운데 정렬(시작 버튼 1200부터), 알림 영역 옆에는 좁은 틈만 남았다
        let taken = [(1200, 2300), (2700, 3084)];
        assert_eq!(spot(&Row { start: 1200, ..row(&taken) }), full(16), "시작 버튼 왼쪽 빈 곳의 왼쪽 끝");
        // 맨 왼쪽에 위젯 버튼이 있으면 그 옆
        let taken = [(20, 300), (1200, 2300), (2700, 3084)];
        assert_eq!(spot(&Row { start: 1200, ..row(&taken) }), full(316));
    }

    #[test]
    fn narrow_one_goes_to_the_widest_hole() {
        let taken = [(0, 1000), (1300, 2000), (2500, 2600), (2900, 3084)];
        assert_eq!(spot(&row(&taken)), Some(Spot { x: 2016, w: 468 }));
        // 비슷하면 오른쪽
        let taken = [(0, 1000), (1360, 2000), (2332, 3084)];
        assert_eq!(spot(&row(&taken)), Some(Spot { x: 2016, w: 300 }));
    }

    #[test]
    fn nothing_when_even_a_narrow_one_does_not_fit() {
        assert_eq!(spot(&row(&[(0, 2600), (2805, 3084)])), None);
        assert_eq!(spot(&row(&[(0, 3080)])), None);
    }

    #[test]
    fn small_width_changes_do_not_shake_it() {
        let mut seat = Seat::default();
        let mut at = |now, l| seat.settle(now, &row(&[(l, 3084)])).unwrap().x;
        let wide = at(0, 2560);
        assert_eq!(wide, 2560 - 16 - W);
        // 조금 좁아지면 오래 지나도 그대로, 다시 넓어져도 그대로
        for t in 1..20 {
            assert_eq!(at(t * 500, if t % 3 == 0 { 2560 } else { 2590 }), wide);
        }
        // 겹치게 넓어지면 바로 비키고, 많이 좁아지면 잠시 뒤 따라간다
        assert_eq!(at(10_000, 2540), 2540 - 16 - W);
        assert_eq!(at(10_500, 2800), 2540 - 16 - W);
        assert_eq!(at(10_650, 2800), 2800 - 16 - W);
    }

    #[test]
    fn returns_when_the_window_is_gone() {
        // 폭이 좁아 조금만 비켰더라도 사라지면 원래 자리로. 잠깐 사라진 것에는 움직이지 않는다.
        let mut seat = Seat::default();
        let moved = seat.settle(0, &row(&[(3060, 3084)]));
        assert_ne!(moved, full(NATURAL));
        assert_eq!(seat.settle(500, &row(&[])), moved);
        assert_eq!(seat.settle(600, &row(&[(3060, 3084)])), moved);
        assert_eq!(seat.settle(1500, &row(&[])), moved);
        assert_eq!(seat.settle(1610, &row(&[])), moved);
        assert_eq!(seat.settle(1620, &row(&[])), full(NATURAL));
    }

    #[test]
    fn follows_the_tray_at_once() {
        // 알림 아이콘이 생기고 없어질 때
        let mut seat = Seat::default();
        seat.settle(0, &row(&[]));
        assert_eq!(seat.settle(480, &Row { natural: NATURAL - 48, ..row(&[]) }), full(NATURAL - 48));
        assert_eq!(seat.settle(960, &row(&[])), full(NATURAL));
        // 비켜 있을 때 알림 영역이 덮어 오면 겹치지 않게 바로
        let argus = [(0, 2398), (2805, 3084)];
        seat.settle(1440, &row(&argus));
        let pushed = [(0, 2398), (2757, 3036)];
        assert_eq!(seat.settle(1920, &Row { natural: NATURAL - 48, ..row(&pushed) }), Some(Spot { x: 2414, w: 327 }));
    }

    #[test]
    fn opening_and_closing_apps_does_not_shake_it() {
        let mut seat = Seat::default();
        let mut w = |now, end| seat.settle(now, &row(&[(0, end), (2805, 3084)])).unwrap().w;
        assert_eq!(w(0, 2310), 463);
        assert_eq!(w(480, 2398), 375, "앱 버튼이 늘면 바로 좁아진다");
        assert_eq!(w(960, 2310), 375);
        assert_eq!(w(1110, 2310), 463, "비면 곧바로 넓어진다");
        // 앱을 잇달아 여닫는 중: 처음 한 번만 따라가고, 그다음부터는 가라앉을 때까지 좁은 채로 둔다
        for t in [1440, 2240, 3040] {
            assert_eq!(w(t, 2398), 375);
            assert_eq!(w(t + 400, 2310), 375);
        }
        assert_eq!(w(4939, 2310), 375);
        assert_eq!(w(4940, 2310), 463, "한동안 비어 있으면 넓어진다");
    }

    #[test]
    fn comes_back_from_floating_only_after_a_while() {
        let mut seat = Seat::default();
        let full_bar = [(0, 2700), (2805, 3084)];
        assert_eq!(seat.settle(0, &row(&full_bar)), None);
        assert_eq!(seat.settle(500, &row(&[(0, 2398), (2805, 3084)])), None);
        assert_eq!(seat.settle(1000, &row(&full_bar)), None);
        assert_eq!(seat.settle(1500, &row(&[(0, 2398)])), None);
        assert_eq!(seat.settle(1650, &row(&[(0, 2398)])), full(NATURAL));
    }

    #[test]
    fn a_new_scale_starts_over() {
        let mut seat = Seat::default();
        seat.settle(0, &row(&[(2578, 3084)]));
        let small = Row { natural: 1258, width: 280, least: 124, gap: 8, slack: 40, start: 0, taken: &[] };
        assert_eq!(seat.settle(1, &small), Some(Spot { x: 1258, w: 280 }));
    }

    /// 우리를 피해 움직이는 프로그램: 우리가 원래 자리로 돌아올 때마다 그 자리를 다시 차지한다
    #[test]
    fn does_not_fight_a_window_that_keeps_pushing_back() {
        let mut seat = Seat::default();
        let (mut now, mut moves, mut last) = (0, 0, None);
        let mut guest = true;
        while now < 600_000 {
            let taken: &[(i32, i32)] = if guest { &[(2805, 3084)] } else { &[] };
            let at = seat.settle(now, &row(taken));
            // 우리가 비키면 떠났다가, 돌아오면 1초 뒤 다시 온다
            guest = at == full(NATURAL);
            moves += (last.is_some() && at != last) as i32;
            last = at;
            now += 50;
        }
        assert!(moves <= 20, "10분 동안 {moves}번 움직였다");
    }

    #[test]
    fn joins_what_touches() {
        assert_eq!(spans(vec![(110, 198), (0, 110), (198, 286), (400, 400), (500, 600), (520, 560)]), [(0, 286), (500, 600)]);
    }

    #[test]
    fn reads_what_the_taskbar_draws() {
        // 실제로 읽은 값: 전체를 감싼 틀, 시작, 앱 버튼, 그 안의 그림, 알림 영역
        let items = [(0, 3840), (0, 110), (110, 198), (130, 178), (198, 286), (3092, 3200), (3760, 3840)];
        assert_eq!(drawn(&items, 3840, 3092, 16), [(0, 286)]);
        // 왼쪽 정렬이면 위젯 버튼이 알림 영역 바로 왼쪽에 온다
        assert_eq!(drawn(&[(0, 286), (2780, 3084), (3092, 3200)], 3840, 3092, 16), [(0, 286), (2780, 3084)]);
    }

    #[test]
    fn counts_everything_in_the_classic_list() {
        let list = (200, 3092);
        let buttons = [(200, 520), (520, 840), (840, 1160)];
        assert_eq!(listed(&buttons, list), buttons);
        // 목록을 통째로 감싼 틀은 앱 버튼이 아니다. 목록이 작업 표시줄의 절반보다 좁아도 마찬가지다.
        assert_eq!(listed(&[(200, 3092), (200, 520), (520, 840)], list), [(200, 520), (520, 840)]);
        assert_eq!(listed(&[(200, 1400), (204, 1396), (204, 500)], (200, 1400)), [(204, 500)]);
        // 버튼 안의 화살표나 그림 때문에 버튼을 틀로 보면 안 된다
        assert_eq!(listed(&[(200, 520), (480, 520)], list), [(200, 520), (480, 520)]);
        // 버튼 하나가 좁은 목록을 가득 채운 것이면 비켜야 한다. 틀인지 모르면 자리를 차지한 것으로 본다.
        assert_eq!(listed(&[(200, 360)], (200, 360)), [(200, 360)]);
        // 같은 것은 한 번만, 폭이 없는 것은 빼고
        assert_eq!(listed(&[(520, 840), (200, 520), (200, 520), (840, 840)], list), [(200, 520), (520, 840)]);
        assert!(listed(&[], list).is_empty());
    }

    #[test]
    fn notices_what_is_gone() {
        let old = [(200, 520), (520, 840), (840, 1160)];
        assert!(!lost(&old, &old) && !lost(&[], &old) && !lost(&[], &[]));
        assert!(!lost(&old, &[(200, 520), (520, 840), (840, 1160), (1160, 1480)]), "늘었다");
        assert!(!lost(&old, &[(200, 680), (680, 1160)]), "덮인 자리는 그대로다");
        assert!(lost(&old, &[]));
        assert!(lost(&old, &[(200, 520), (840, 1160)]), "가운데가 빠졌다");
        assert!(lost(&old, &[(200, 500), (500, 800), (800, 1100)]), "좁아졌다");
    }

    /// 여러 화면과 설정을 모두 섞어, 어디서도 겹치지 않고 자리가 있으면 반드시 쓰는지
    #[test]
    fn never_overlaps_in_any_setup() {
        let mut seen = [0; 4];
        for (screen, scale) in [(1366, 1.0), (1366, 1.25), (1920, 1.0), (1920, 1.25), (1920, 1.5), (2560, 1.0), (2560, 1.5), (3840, 1.5), (3840, 1.75), (3840, 2.0)] {
            let px = |v: f64| (v * scale) as i32;
            for centered in [false, true] {
                for apps in [0, 3, 8, 14, 20, 26, 40] {
                    for widgets in [false, true] {
                        // 알림 영역 옆에 붙는 프로그램들의 폭 (Argus 140, TrafficMonitor 100~260, FluentFlyout 216)
                        for guests in [&[][..], &[140.0], &[260.0], &[140.0, 216.0], &[100.0, 216.0, 300.0]] {
                            let tray = screen - px(374.0);
                            let mut end = tray - px(4.0);
                            let mut taken = Vec::new();
                            if widgets {
                                taken.push(if centered { (px(8.0), px(150.0)) } else { (end - px(150.0), end) });
                                if !centered { end -= px(154.0); }
                            }
                            for w in guests {
                                taken.push((end - px(*w), end));
                                end -= px(*w + 4.0);
                            }
                            // 앱 버튼은 자리가 모자라면 넘침 메뉴로 들어간다
                            let buttons = px(55.0 + 44.0 * apps as f64).min(end - px(160.0)).max(px(55.0));
                            let start = if centered { ((screen - buttons) / 2).min(end - buttons).max(0) } else { 0 };
                            taken.push((start, start + buttons));
                            let r = Row {
                                natural: tray - px(8.0) - px(280.0), width: px(280.0), least: px(124.0), gap: px(8.0), slack: px(40.0), start, taken: &taken,
                            };
                            let at = spot(&r);
                            let what = format!("{screen} x{scale} 가운데={centered} 앱={apps} 위젯={widgets} {guests:?} {taken:?} → {at:?}");
                            if let Some(s) = at {
                                assert!(taken.iter().all(|&(l, r)| s.x + s.w <= l || s.x >= r), "겹침 {what}");
                                assert!(s.x >= 0 && s.x + s.w <= tray, "벗어남 {what}");
                                assert!(s.w >= r.least && s.w <= r.width, "크기 {what}");
                                assert!(r.free(s), "간격 {what}");
                            }
                            // 온전한 크기의 빈 곳이 있는데 좁아지거나 떠나지 않는다
                            let room = |w: i32| (r.gap..=tray - r.gap - w).any(|x| r.free(Spot { x, w }));
                            assert_eq!(at.is_some_and(|s| s.w == r.width), room(r.width), "{what}");
                            assert_eq!(at.is_some(), room(r.least), "{what}");
                            seen[match at { None => 0, Some(s) if s == r.home() => 1, Some(s) if s.w == r.width => 2, _ => 3 }] += 1;
                        }
                    }
                }
            }
        }
        assert!(seen.iter().all(|&n| n > 10), "네 가지 결과가 모두 나와야 뜻이 있다: {seen:?}");
    }

    fn child(l: i32, r: i32) -> Seen {
        Seen { rect: Area { l, t: 0, r, b: 96 }, child: true, topmost: false, faded: false, popup: false, cut: false }
    }
    fn floating(l: i32, t: i32, r: i32, b: i32) -> Seen {
        Seen { rect: Area { l, t, r, b }, child: false, topmost: true, faded: false, popup: false, cut: false }
    }
    fn room(w: Seen) -> bool {
        takes_room(&w, 3840, 96)
    }

    #[test]
    fn small_windows_on_the_taskbar_take_room() {
        assert!(room(child(2578, 3084)));
        assert!(room(floating(2600, 8, 3000, 88)));
    }

    #[test]
    fn overlays_and_leftovers_do_not_take_room() {
        assert!(!room(child(0, 3840)), "작업 표시줄을 덮는 투명한 창");
        assert!(room(Seen { cut: true, ..child(0, 3840) }), "FluentFlyout처럼 덮되 보이는 곳만 잘라 둔 창");
        assert!(!room(child(500, 500)), "크기 없는 창");
        assert!(!room(Seen { rect: Area { l: 10, t: 300, r: 200, b: 396 }, ..child(0, 0) }), "화면 밖에 치워 둔 창");
        // 실제로 있는 창: 완전히 투명하게 해 둔 알림 창 (314×50)
        assert!(!room(Seen { faded: true, ..floating(314, 46, 628, 96) }));
        assert!(!room(Seen { popup: true, ..floating(2600, 40, 2800, 90) }));
    }

    #[test]
    fn windows_that_only_reach_the_taskbar_do_not_take_room() {
        assert!(!room(floating(1251, -1960, 3783, 40)), "작업 표시줄까지 내려온 큰 창");
        assert!(!room(floating(2600, -80, 3000, 20)), "바로 위에 뜬 창");
        assert!(!room(Seen { topmost: false, ..floating(2600, 8, 3000, 88) }), "작업 표시줄에 가려지는 창");
    }

    #[test]
    fn child_windows_count_at_once() {
        let mut g = Guests::default();
        assert_eq!(g.update(0, &[(7, (2578, 3084), true)], |_| Fate::Gone), [(2578, 3084)]);
        // 넓어진 폭도, 떠난 것도 바로
        assert_eq!(g.update(20, &[(7, (2500, 3084), true)], |_| Fate::Gone), [(2500, 3084)]);
        assert!(!g.due(20));
        assert!(g.update(40, &[], |_| Fate::Gone).is_empty());
    }

    #[test]
    fn floating_windows_count_only_after_a_while() {
        let mut g = Guests::default();
        assert!(g.update(0, &[(7, (10, 20), false)], |_| Fate::Here).is_empty());
        assert!(g.due(0), "곧 다시 본다");
        assert_eq!(g.update(150, &[(7, (10, 20), false)], |_| Fate::Here), [(10, 20)]);
        // 잠깐 떴다 사라진 창
        assert_eq!(g.update(1000, &[(7, (10, 20), false), (8, (30, 40), false)], |_| Fate::Here), [(10, 20)]);
        assert_eq!(g.update(1200, &[(7, (10, 20), false)], |_| Fate::Here), [(10, 20)]);
        assert!(!g.due(1200));
    }

    /// Argus가 그대로 있는데 상태창이 원래 자리로 돌아가 겹친 일이 있었다. 못 본 것을 떠난 것으로 여기면 안 된다
    #[test]
    fn a_window_that_is_still_there_keeps_its_place() {
        let mut g = Guests::default();
        g.update(0, &[(7, (2805, 3084), true)], |_| Fate::Here);
        for t in 1..200 {
            assert_eq!(g.update(t * 480, &[], |id| { assert_eq!(id, 7); Fate::Here }), [(2805, 3084)]);
        }
        // 투명해지거나 가려진 것은 한동안 지켜본다
        let t = 199 * 480;
        assert_eq!(g.update(t + 900, &[], |_| Fate::Faint), [(2805, 3084)]);
        assert!(g.due(t + 900));
        assert_eq!(g.update(t + 950, &[(7, (2805, 3084), true)], |_| Fate::Faint), [(2805, 3084)], "다시 보이면 처음부터 센다");
        assert_eq!(g.update(t + 1900, &[], |_| Fate::Faint), [(2805, 3084)]);
        assert!(g.update(t + 1950, &[], |_| Fate::Faint).is_empty());
    }

    #[test]
    fn a_half_read_taskbar_is_not_trusted() {
        assert!(whole(true, true) && whole(false, true) && whole(false, false));
        assert!(!whole(true, false));
    }

    fn glide(g: &mut Glide, ms: usize) -> Vec<(i32, i32)> {
        (0..ms / 4).map(|_| { g.step(4.0); g.at() }).collect()
    }

    #[test]
    fn glides_to_the_new_place() {
        let mut g = Glide::default();
        g.set(2414, 2789);
        assert!(g.done() && g.at() == (2414, 2789));
        g.to(2229, 2789);
        let way = glide(&mut g, 600);
        assert!(way.windows(2).all(|p| p[1].0 <= p[0].0), "한 방향으로만: {way:?}");
        assert!(way.iter().all(|p| p.1 == 2789), "그대로인 쪽 끝은 움직이지 않는다");
        let near = way.iter().position(|p| p.0 - 2229 <= 2).unwrap() * 4;
        assert!((180..=350).contains(&near), "{near}ms");
        assert!(g.done() && g.at() == (2229, 2789));
    }

    #[test]
    fn a_change_of_mind_keeps_the_speed() {
        let mut g = Glide::default();
        g.set(1000, 1560);
        g.to(1400, 1560);
        let first = glide(&mut g, 80);
        let fast = first[first.len() - 1].0 - first[first.len() - 2].0;
        g.to(1000, 1560);
        let back = glide(&mut g, 700);
        assert!((back[0].0 - first[first.len() - 1].0 - fast).abs() <= 3, "튀지 않고 이어진다: {fast} {:?}", &back[..3]);
        assert_eq!(g.at(), (1000, 1560));
        let all: Vec<_> = first.into_iter().chain(back).collect();
        assert!(all.windows(2).all(|p| (p[1].0 - p[0].0).abs() <= 24), "{all:?}");
    }

    /// 화면이 앱보다 늦게 그려도 그림이 창 모양에 잘리지 않고, 끝나면 딱 맞는다
    #[test]
    fn the_window_covers_what_the_page_may_be_drawing() {
        let mut g = Glide::default();
        g.set(1000, 1560);
        g.to(700, 1100);
        let mut way = vec![(1000, 1560)];
        while !g.done() {
            g.step(4.0);
            way.push(g.at());
            let (l, r) = g.cover();
            for late in [0, 10, 25] {
                let p = way[way.len().saturating_sub(1 + late)];
                assert!(l <= p.0 && p.1 <= r, "{late} {p:?} {:?}", (l, r));
            }
            assert!(way.len() < 200);
        }
        assert_eq!(g.at(), (700, 1100));
    }

    #[test]
    fn does_not_cross_over_others() {
        let argus = [(2805, 3084)];
        assert!(!blocked((2414, 2789), (2516, 3076), &argus), "겹쳐 있는 자리끼리는 미끄러진다");
        assert!(blocked((3100, 3300), (2414, 2789), &argus) && blocked((2414, 2789), (3100, 3300), &argus));
        assert!(!blocked((1000, 1560), (2000, 2560), &argus));
    }

    // 주 모니터(배율 200%)와 오른쪽에 세워 둔 모니터
    const MAIN: Area = Area { l: 0, t: 0, r: 3840, b: 2160 };
    const SIDE: Area = Area { l: 3840, t: 61, r: 4920, b: 1981 };

    #[test]
    fn compact_and_vertical_taskbars() {
        let bar = Area { l: 0, t: 0, r: 1920, b: 30 };
        assert_eq!(tray_height(bar, 1.0), Some(30));
        assert_eq!(tray_height(Area { b: 60, ..bar }, 2.0), Some(60));
        assert_eq!(tray_height(Area { b: 48, ..bar }, 1.0), Some(40));
        let left = Area { r: 70, b: 1080, ..bar };
        assert_eq!(tray_height(left, 1.0), None);
        let work = Area { l: 70, t: 0, r: 1920, b: 1080 };
        assert_eq!(beside_bar(left, work, 280, 40, 8, 0), (78, 1032));
        assert_eq!(beside_bar(bar, Area { t: 30, ..work }, 280, 40, 8, 0), (1632, 38));
        let right = Area { l: 1920, r: 1990, ..left };
        assert_eq!(beside_bar(right, work, 280, 40, 8, 0), (1632, 1032));
    }

    #[test]
    fn beside_a_hidden_taskbar_leaves_room_for_it() {
        // 숨어 있는 작업 표시줄(두께 96)은 화면 끝에 2px만 남고, 작업 영역은 화면 전체다
        let hidden = Area { l: 0, t: 2158, r: 3840, b: 2254 };
        let work = clear_of(hidden, MAIN, MAIN);
        assert_eq!(work, Area { b: 2064, ..MAIN });
        assert_eq!(beside_bar(hidden, work, 560, 80, 16, 0), (3264, 1968));
        assert_eq!(clear_of(Area { t: 2064, b: 2160, ..hidden }, MAIN, Area { b: 2064, ..MAIN }).b, 2064, "숨지 않는 작업 표시줄은 이미 빠져 있다");
        assert_eq!(clear_of(Area { t: -94, b: 2, ..hidden }, MAIN, MAIN).t, 96);
        assert_eq!(clear_of(Area { l: -122, t: 0, r: 2, b: 2160 }, MAIN, MAIN).l, 124);
        assert_eq!(clear_of(Area { l: 3838, t: 0, r: 3962, b: 2160 }, MAIN, MAIN).r, 3716);
    }

    #[test]
    fn dropped_place_is_kept_when_visible() {
        assert_eq!(fit_into(1200, 700, 560, 80, MAIN), (1200, 700));
        assert_eq!(fit_into(4000, 100, 280, 40, SIDE), (4000, 100));
    }

    #[test]
    fn comes_back_inside_the_screen() {
        assert_eq!(fit_into(3700, 2150, 560, 80, MAIN), (3280, 2080));
        assert_eq!(fit_into(-50, -50, 560, 80, MAIN), (0, 0));
        // 옆 모니터를 뺐을 때: 가장 가까운 주 모니터의 오른쪽 끝
        assert_eq!(fit_into(4000, 100, 560, 80, MAIN), (3280, 100));
        assert_eq!(fit_into(3700, 0, 280, 40, SIDE), (3840, 61));
    }

    #[test]
    fn keeps_the_left_top_corner_when_larger_than_the_screen() {
        assert_eq!(fit_into(50, 50, 500, 80, Area { l: 0, t: 0, r: 400, b: 60 }), (0, 0));
    }

    #[test]
    fn opens_up_when_it_fits() {
        assert!(!opens_below(600.0, 400.0, 380.0, None));
        assert!(!opens_below(400.0, 900.0, 380.0, None));
    }

    #[test]
    fn opens_down_near_the_top() {
        assert!(opens_below(100.0, 900.0, 380.0, None));
        // 양쪽 다 모자라면 넓은 쪽
        assert!(opens_below(200.0, 300.0, 380.0, None));
        assert!(!opens_below(300.0, 200.0, 380.0, None));
    }

    #[test]
    fn dragging_does_not_flip_until_it_must() {
        assert!(opens_below(500.0, 500.0, 380.0, Some(true)), "아래로 연 채 가운데로 끌어 내릴 때");
        assert!(!opens_below(900.0, 100.0, 380.0, Some(true)), "아래에 자리가 없어지면 위로");
        assert!(opens_below(100.0, 900.0, 380.0, Some(false)));
    }
}

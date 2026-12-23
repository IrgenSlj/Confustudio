//! A look whose colours say their roles.

use super::*;

/// How far a colour may move, each way: too little to see.
const STEPS: i16 = 3;

impl Tokens {
    /// The same look with no two colour roles alike, nor like one of the
    /// palette or a shadow: where some are, they move by a few steps of
    /// 255. A shape drawn in it tells by its colour the role it drew.
    pub fn told_apart(&self) -> Tokens {
        let mut apart = self.clone();
        let mut taken: Vec<Rgba> = self.palette.to_vec();
        for name in Shadows::NAMES {
            taken.extend(self.shadow(name).unwrap_or(&[]).iter().map(|l| l.colour));
        }
        let roles = (apart.colours.colours_mut()).chain(apart.speaker.colours_mut());
        for role in roles {
            if let Some(free) = near(*role).find(|c| !taken.contains(c)) {
                *role = free;
            }
            taken.push(*role);
        }
        apart
    }
}

/// `c` and the colours around it, the nearest first.
fn near(c: Rgba) -> impl Iterator<Item = Rgba> {
    let moved = move |r: i16, g: i16, b: i16| {
        let by = |channel: u8, n: i16| u8::try_from(i16::from(channel) + n).ok();
        Some(Rgba {
            r: by(c.r, r)?,
            g: by(c.g, g)?,
            b: by(c.b, b)?,
            a: c.a,
        })
    };
    (0..=STEPS).flat_map(move |far| {
        let side = move || -far..=far;
        (side().flat_map(move |r| side().flat_map(move |g| side().map(move |b| (r, g, b)))))
            .filter(move |&(r, g, b)| r.abs().max(g.abs()).max(b.abs()) == far)
            .filter_map(move |(r, g, b)| moved(r, g, b))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_told_apart_has_a_colour_for_every_role_and_looks_the_same() {
        for theme in [STUDIO, STAGE] {
            let look = Tokens::built_in(theme).expect("a theme");
            let apart = look.told_apart();
            let mut seen = look.palette.to_vec();
            for name in Colours::NAMES.iter().chain(Speaker::NAMES) {
                let (Some(was), Some(now)) = (look.colour(name), apart.colour(name)) else {
                    continue;
                };
                assert!(!seen.contains(&now), "{theme}: {name} is told apart");
                seen.push(now);
                let far = |a: u8, b: u8| i16::from(a.abs_diff(b)) <= STEPS;
                assert!(far(was.r, now.r) && far(was.g, now.g) && far(was.b, now.b));
                assert_eq!(was.a, now.a);
            }
            assert_eq!(apart.palette, look.palette);
        }
    }
}

//! Shops: every vendor's stock in Dereth searched at once (`ac_world::shops`), in the inventory's
//! search language with its kind chips (`covers:lowerarm shirt`, `type:armor value<500`). A row
//! names the ware, its price at that counter, what it covers, the vendor, where the vendor stands
//! and how far off; Go sets off a visit to the vendor, as a vendor clicked on the map does.

use std::collections::BTreeMap;

use ac_client::items::{slot_line, ItemStats};
use ac_world::landmarks::{Kind, Landmark};
use ac_world::shops::Shop;
use glam::{Vec2, Vec3};

use super::map::coords_of;
use super::{caption, stats_tooltip, title_bar, window, Filter, Source};
use crate::{egui, Ctx, Plugin};

pub(crate) const ID: &str = "shop_search";

/// Most rows drawn at once: a search for "a" matches most of the 46,000 shelves.
const MOST_ROWS: usize = 200;

/// One ware on one vendor's shelf.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shelf {
    /// Index into [`Catalogue::wares`].
    pub ware: usize,
    /// What this counter charges (`Shop::charges_for`).
    pub price: u32,
    pub vendor: String,
    pub cell: u32,
    /// The vendor's world position.
    pub at: Vec3,
    /// What stands between a character and the counter, in words.
    pub gate: Option<String>,
}

/// Every ware sold anywhere once, as the search reads it, and every shelf it stands on.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Catalogue {
    pub wares: Vec<ItemStats>,
    pub shelves: Vec<Shelf>,
    pub shops: usize,
}

/// The orders the rows can be put in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sort {
    #[default]
    Distance,
    Price,
    Name,
}

const SORTS: [(Sort, &str); 3] = [
    (Sort::Distance, "distance"),
    (Sort::Price, "price"),
    (Sort::Name, "name"),
];

impl Catalogue {
    pub(crate) fn of(shops: &[Shop]) -> Self {
        let mut index: BTreeMap<u32, usize> = BTreeMap::new();
        let mut c = Catalogue {
            shops: shops.len(),
            ..Default::default()
        };
        for shop in shops {
            for w in &shop.sells {
                let ware = *index.entry(w.wcid).or_insert_with(|| {
                    c.wares.push(ItemStats::of_ware(w));
                    c.wares.len() - 1
                });
                c.shelves.push(Shelf {
                    ware,
                    price: shop.charges_for(w),
                    vendor: shop.name.clone(),
                    cell: shop.cell,
                    at: shop.at,
                    gate: shop.gate.as_ref().map(|g| g.tell()),
                });
            }
        }
        c
    }

    /// The shelves holding a ware `filter` keeps, in `sort` order (`from` measures distance;
    /// unknown, the distance order is the price order); none for a filter narrowing nothing.
    pub(crate) fn found(
        &self,
        filter: &Filter,
        sort: Sort,
        descending: bool,
        from: Option<Vec2>,
    ) -> Vec<usize> {
        if !filter.filtering() {
            return Vec::new();
        }
        let mut kept = vec![false; self.wares.len()];
        for i in filter.matching(&self.wares, |s| s) {
            kept[i] = true;
        }
        let mut rows: Vec<usize> = (0..self.shelves.len())
            .filter(|i| kept[self.shelves[*i].ware])
            .collect();
        let far = |i: usize| from.map_or(0.0, |p| p.distance(self.shelves[i].at.truncate()));
        let price = |i: usize| self.shelves[i].price;
        let name = |i: usize| &self.wares[self.shelves[i].ware].name;
        rows.sort_by(|a, b| {
            let o = match sort {
                Sort::Distance => far(*a).total_cmp(&far(*b)),
                Sort::Price => price(*a).cmp(&price(*b)),
                Sort::Name => name(*a).cmp(name(*b)),
            };
            let o = if descending { o.reverse() } else { o };
            o.then(price(*a).cmp(&price(*b)))
        });
        rows
    }
}

/// "340 m", "1.2 km".
fn distance_words(metres: f32) -> String {
    if metres < 1000.0 {
        format!("{metres:.0} m")
    } else {
        format!("{:.1} km", metres / 1000.0)
    }
}

/// What the search draws: the catalogue and where the character stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ShopsView {
    pub from: Option<Vec2>,
}

#[derive(Default)]
pub(crate) struct State {
    pub filter: Filter,
    pub sort: Sort,
    pub descending: bool,
    /// The rows last found and what found them: worked out again only when that changes.
    found: Option<(Asked, Vec<usize>)>,
}

/// What a search was: its line, kind chip, order, and the 50 m square the character stood in.
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    search: String,
    kind: usize,
    sort: Sort,
    descending: bool,
    spot: Option<(i32, i32)>,
}

impl State {
    fn rows(&mut self, cat: &Catalogue, from: Option<Vec2>) -> &[usize] {
        // Re-sorted by distance once the character has moved 50 m.
        let asked = Asked {
            search: self.filter.search.clone(),
            kind: self.filter.kind,
            sort: self.sort,
            descending: self.descending,
            spot: from.map(|p| ((p.x / 50.0) as i32, (p.y / 50.0) as i32)),
        };
        if self.found.as_ref().is_none_or(|f| f.0 != asked) {
            let rows = cat.found(&self.filter, self.sort, self.descending, from);
            self.found = Some((asked, rows));
        }
        self.found.as_ref().map_or(&[], |f| &f.1)
    }
}

/// What the person clicked.
#[derive(Default)]
struct Actions {
    /// A shelf whose vendor to go to.
    visit: Option<usize>,
    close: bool,
}

fn draw(egui: &egui::Context, cat: &Catalogue, v: &ShopsView, st: &mut State) -> Actions {
    let mut a = Actions::default();
    let w = egui.viewport_rect().width();
    window(
        ID,
        egui::pos2(w * 0.5 - 360.0, 80.0),
        egui::vec2(720.0, 520.0),
        200,
        8,
    )
    .show(egui, |ui| {
        ui.set_min_size(egui::vec2(704.0, 504.0));
        title_bar(ui, ID, "Shops");
        st.filter.draw(ui, "shop_search.filter", 320.0);
        ui.horizontal(|ui| {
            caption(ui, "sort");
            let now = SORTS.iter().find(|s| s.0 == st.sort).map_or("", |s| s.1);
            egui::ComboBox::from_id_salt("shop_search.sort")
                .selected_text(now)
                .width(90.0)
                .show_ui(ui, |ui| {
                    for (sort, label) in SORTS {
                        if ui.selectable_label(st.sort == sort, label).clicked() {
                            st.sort = sort;
                        }
                    }
                });
            if ui
                .small_button(if st.descending { "desc" } else { "asc" })
                .clicked()
            {
                st.descending = !st.descending;
            }
        });
        let rows = st.rows(cat, v.from).to_vec();
        if !st.filter.filtering() {
            caption(
                ui,
                format!(
                    "Search the stock of all {} vendors ({} wares): covers:lowerarm shirt, type:armor value<500",
                    cat.shops,
                    cat.wares.len()
                ),
            );
            return;
        }
        let more = rows.len().saturating_sub(MOST_ROWS);
        caption(
            ui,
            if more > 0 {
                format!("{} shelves; the first {MOST_ROWS} shown", rows.len())
            } else {
                format!("{} shelves", rows.len())
            },
        );
        egui::ScrollArea::vertical()
            .id_salt("shop_search.rows")
            .max_height(400.0)
            .show(ui, |ui| {
                egui::Grid::new("shop_search.grid")
                    .num_columns(7)
                    .spacing([10.0, 3.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for h in ["", "item", "price", "covers", "vendor", "where", "how far"] {
                            caption(ui, h);
                        }
                        ui.end_row();
                        for i in rows.into_iter().take(MOST_ROWS) {
                            let s = &cat.shelves[i];
                            let ware = &cat.wares[s.ware];
                            if ui
                                .small_button("Go")
                                .on_hover_text(format!("go to {}", s.vendor))
                                .clicked()
                            {
                                a.visit = Some(i);
                            }
                            ui.label(&ware.name)
                                .on_hover_ui(|ui| stats_tooltip(ui, &ware.name, ware));
                            ui.label(format!("{}p", s.price));
                            ui.label(slot_line(ware.valid_locations).map_or(String::new(), |l| l.1));
                            let vendor = ui.label(&s.vendor);
                            if let Some(g) = &s.gate {
                                vendor.on_hover_text(format!("needs {g}"));
                            }
                            ui.label(coords_of(s.at.truncate()));
                            let far = v.from.map(|p| p.distance(s.at.truncate()));
                            ui.label(far.map_or(String::new(), distance_words));
                            ui.end_row();
                        }
                    });
            });
    });
    if super::closed(ID) {
        a.close = true;
    }
    a
}

#[derive(Default)]
pub(crate) struct ShopSearch {
    pub show: bool,
    source: Source<ShopsView>,
    state: State,
    /// Built the first time the window opens: 46,000 shelves are not worth holding unasked.
    catalogue: Option<Catalogue>,
}

impl ShopSearch {
    pub(crate) fn demo() -> Self {
        let mut state = State::default();
        state.filter.search = "covers:lowerarm shirt".into();
        ShopSearch {
            show: true,
            source: Source::Demo(ShopsView {
                from: Some(Vec2::new(24_480.0 + 113.0, 24_480.0 + 200.0)),
            }),
            state,
            catalogue: None,
        }
    }
}

impl Plugin for ShopSearch {
    fn name(&self) -> &str {
        ID
    }

    fn ui(&mut self, cx: &mut Ctx, egui: &egui::Context) {
        if let Some(ask) = super::take_open(cx.board, ID) {
            self.show = ask.apply(self.show);
        }
        if !self.show {
            return;
        }
        let v = match &self.source {
            Source::Demo(d) => d.clone(),
            Source::Live => ShopsView {
                from: cx
                    .try_client()
                    .and_then(|c| c.my_position())
                    .map(|p| p.truncate()),
            },
        };
        let cat = self
            .catalogue
            .get_or_insert_with(|| Catalogue::of(ac_world::shops::all()));
        let a = draw(egui, cat, &v, &mut self.state);
        if a.close {
            self.show = false;
        }
        let Some(i) = a.visit else { return };
        let s = &cat.shelves[i];
        let l = Landmark {
            kind: Kind::Vendor,
            name: s.vendor.clone(),
            cell: s.cell,
            at: s.at,
        };
        if !matches!(self.source, Source::Live) {
            return;
        }
        let Some(c) = cx.try_client() else { return };
        let line = if c.visit_landmark(&l) {
            format!("going to {}", l.name)
        } else {
            format!("no way to {}", l.name)
        };
        cx.log(line);
    }

    fn key(&mut self, _cx: &mut Ctx, key: egui::Key, pressed: bool) -> bool {
        if pressed && crate::keys::bound(ID, key) {
            self.show = !self.show;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac_world::shops::Ware;

    fn shop(name: &str, x: f32, sells: Vec<Ware>) -> Shop {
        Shop {
            wcid: 1,
            name: name.into(),
            cell: 0xA9B4_0019,
            at: Vec3::new(x, 0.0, 0.0),
            sells,
            buys: 0,
            min_value: 0,
            max_value: 0,
            buy_rate: 0.5,
            sell_rate: 1.0,
            gate: None,
        }
    }

    fn ware(wcid: u32, name: &str, value: u32, slots: u32) -> Ware {
        Ware {
            wcid,
            name: name.into(),
            item_type: ac_world::item_type::CLOTHING,
            value,
            slots,
        }
    }

    #[test]
    fn a_lower_arm_shirt_is_found_on_every_shelf_nearest_first_and_nothing_unasked() {
        let shirt = ware(130, "Shirt", 15, 0x1E);
        let tunic = ware(131, "Tunic", 10, 0x0A);
        let cat = Catalogue::of(&[
            shop("Far Tailor", 5_000.0, vec![shirt.clone(), tunic.clone()]),
            shop("Near Tailor", 100.0, vec![shirt, tunic]),
        ]);
        assert_eq!(cat.wares.len(), 2, "a ware is read once");
        let mut f = Filter::default();
        assert!(cat.found(&f, Sort::Distance, false, None).is_empty());
        f.search = "covers:lowerarm".into();
        let rows = cat.found(&f, Sort::Distance, false, Some(Vec2::ZERO));
        let vendors: Vec<&str> = rows
            .iter()
            .map(|i| cat.shelves[*i].vendor.as_str())
            .collect();
        assert_eq!(vendors, ["Near Tailor", "Far Tailor"]);
        assert!(rows
            .iter()
            .all(|i| cat.wares[cat.shelves[*i].ware].name == "Shirt"));
        let far_first = cat.found(&f, Sort::Distance, true, Some(Vec2::ZERO));
        assert_eq!(cat.shelves[far_first[0]].vendor, "Far Tailor");
        // By price, the tunic's cheaper shelves come before the shirt's.
        f.search = "type:clothing".into();
        let rows = cat.found(&f, Sort::Price, false, None);
        assert_eq!(cat.wares[cat.shelves[rows[0]].ware].name, "Tunic");
        assert_eq!(distance_words(340.4), "340 m");
        assert_eq!(distance_words(1_249.0), "1.2 km");
    }

    #[test]
    fn every_shop_is_searched_and_a_lower_arm_shirt_is_on_sale() {
        let cat = Catalogue::of(ac_world::shops::all());
        let f = Filter {
            search: "covers:lowerarm shirt".into(),
            ..Default::default()
        };
        let rows = cat.found(&f, Sort::Price, false, None);
        assert!(rows
            .iter()
            .any(|i| cat.wares[cat.shelves[*i].ware].name == "Shirt"));
    }
}

//! What only the website has (UI fixes U63.7): models and materials that were
//! put there after this program was made, or that it does not carry. They
//! stand on the library's shelves with the others and come when they are
//! wanted.

use crate::library::{Item, ItemKind, Library, Loaded, Pack, Style};
use crate::pieces::online::{self, Online};

/// The id of the pack with the website's models.
pub(crate) const PACK: &str = "website";
/// The id of the pack with materials for the parts of things.
pub(crate) const MATERIALS: &str = "materials";

/// Where a thing stands whose shelf on the website is wider than ours: by a
/// word in its id. The first that fits counts.
const PLACES: [(&str, &str, &str); 37] = [
    ("furniture", "lamp", "furniture/lamps"),
    ("furniture", "basin", "furniture/bathroom"),
    ("furniture", "basins", "furniture/bathroom"),
    ("furniture", "bath", "furniture/bathroom"),
    ("furniture", "shower", "furniture/bathroom"),
    ("furniture", "towel", "furniture/bathroom"),
    ("furniture", "urinal", "furniture/bathroom"),
    ("furniture", "wc", "furniture/bathroom"),
    ("furniture", "washer", "furniture/bathroom"),
    ("furniture", "kitchen", "furniture/kitchen"),
    ("furniture", "worktop", "furniture/kitchen"),
    ("furniture", "fridge", "furniture/kitchen"),
    ("furniture", "kettle", "furniture/kitchen"),
    ("furniture", "pan", "furniture/kitchen"),
    ("furniture", "setting", "furniture/kitchen"),
    ("furniture", "desk", "furniture/office"),
    ("furniture", "office", "furniture/office"),
    ("furniture", "cabinet", "furniture/office"),
    ("furniture", "copier", "furniture/office"),
    ("furniture", "cubicles", "furniture/office"),
    ("furniture", "reception", "furniture/office"),
    ("furniture", "meeting", "furniture/office"),
    ("furniture", "waiting", "furniture/office"),
    ("furniture", "whiteboard", "furniture/office"),
    ("furniture", "noticeboard", "furniture/office"),
    ("furniture", "letterboxes", "furniture/office"),
    ("furniture", "cooler", "furniture/office"),
    ("street", "fence", "street/fences and walls"),
    ("street", "hoarding", "street/fences and walls"),
    ("street", "hay", "street/goods"),
    ("street", "crate", "street/goods"),
    ("street", "churns", "street/goods"),
    ("street", "logs", "street/goods"),
    ("street", "signpost", "street/lamps and signs"),
    ("street", "power", "street/lamps and signs"),
    ("street", "flagpole", "street/lamps and signs"),
    ("street", "billboard", "street/lamps and signs"),
];

/// Our shelf for a model: by a word of its id; else the shelf where all the
/// models of ours stand that the website has beside it, or what theirs have
/// in common; else the website's own.
fn place(of: &Online, beside: &[&str]) -> String {
    let word = |w: &str| of.id.split('-').any(|part| part == w);
    if let Some((_, _, at)) = PLACES.iter().find(|(shelf, w, _)| *shelf == of.shelf && word(w)) {
        return (*at).into();
    }
    let mut common: Option<Vec<&str>> = None;
    for category in beside {
        let steps: Vec<&str> = category.split('/').collect();
        common = Some(match common {
            None => steps,
            Some(was) => {
                let same = was.iter().zip(&steps).take_while(|(a, b)| a == b).count();
                was[..same].to_vec()
            }
        });
    }
    let common = common.map(|c| c.join("/")).filter(|c| !c.is_empty());
    common.unwrap_or_else(|| if of.shelf.is_empty() { "more".into() } else { of.shelf.clone() })
}

/// The website's models that none of `ours` is. `None`: nothing is known of
/// the website, or it has no other.
pub(crate) fn pack(ours: &[Loaded]) -> Option<Loaded> {
    let list = online::known()?;
    from_list(&list.items, ours)
}

fn from_list(list: &[Online], ours: &[Loaded]) -> Option<Loaded> {
    let known: std::collections::HashMap<&str, &str> = (ours.iter())
        .flat_map(|p| p.pack.items.iter().map(|i| (i.id.as_str(), i.category.as_str())))
        .collect();
    let mut shelves: std::collections::HashMap<&str, Vec<&str>> = Default::default();
    for o in list {
        if let Some(category) = known.get(o.id.as_str()).filter(|c| !c.is_empty()) {
            shelves.entry(&o.shelf).or_default().push(category);
        }
    }
    let new = |o: &&Online| !known.contains_key(o.id.as_str());
    let items: Vec<Item> = (list.iter().filter(new))
        .map(|o| {
            let beside = shelves.get(o.shelf.as_str()).map(Vec::as_slice).unwrap_or_default();
            let words = [&o.kind, &o.shelf].into_iter().flat_map(|t| t.split([' ', ',', '-']));
            let words = words.filter(|w| w.len() > 2).map(str::to_lowercase);
            let mut tags: Vec<String> = o.tags.iter().map(|t| t.to_lowercase()).collect();
            for w in words {
                if !tags.contains(&w) {
                    tags.push(w);
                }
            }
            Item {
                id: o.id.clone(),
                name: o.name.clone(),
                kind: ItemKind::Model,
                category: place(o, beside),
                style: Some(Style::Realistic),
                tags,
                files: Vec::new(),
                online: Some(o.id.clone()),
                thumbnail: Some(o.id.clone()),
                triangles: Some(o.triangles).filter(|n| *n > 0),
                size_m: Some(o.size_m).filter(|s| s.iter().any(|m| *m > 0.0)),
                pivot: Default::default(),
                open: true,
                shared_uvs: true,
                licence: Some(o.licence.clone()).filter(|l| !l.trim().is_empty()),
                source: None,
                moves: Vec::new(),
                views: Vec::new(),
            }
        })
        .collect();
    let name = "Library on the website";
    let pack = Pack { licence: "CC0-1.0".into(), items, ..Pack::empty(name) };
    (!pack.items.is_empty()).then(|| Loaded::built_in(PACK, pack))
}

/// Materials for the parts of things, as a pack: those of the program, and
/// what the website has besides. The tools of agents have them by
/// `material_search`; here they are for a shelf with pictures.
pub fn materials() -> Loaded {
    let list = include_str!("../library/materials.json");
    let mut pack: Pack = serde_json::from_str(list).unwrap_or_else(|_| Pack::empty("Materials"));
    let ours = bhippi_material::Library::built_in();
    for m in crate::materials::all().materials.values() {
        if ours.materials.contains_key(&m.id) {
            continue;
        }
        pack.items.push(Item {
            id: m.id.clone(),
            name: m.name.clone(),
            kind: ItemKind::Material,
            category: format!("materials/{}", m.kind),
            style: Some(Style::Realistic),
            tags: vec!["material".into(), m.kind.clone(), m.family.clone()],
            files: Vec::new(),
            online: Some(m.id.clone()),
            thumbnail: Some(m.id.clone()),
            triangles: None,
            size_m: None,
            pivot: Default::default(),
            open: false,
            shared_uvs: false,
            licence: None,
            source: None,
            moves: Vec::new(),
            views: Vec::new(),
        });
    }
    Loaded::built_in(MATERIALS, pack)
}

/// Whether an item is a model that comes from our website.
pub(crate) fn is(pack: &Loaded, item: &Item) -> bool {
    pack.id == PACK && item.online.is_some() && pack.is_built_in()
}

/// The picture of an item that is not in the program. `wait`: from the
/// website when it is not on this PC yet.
pub(crate) fn picture(pack: &Loaded, item: &Item, wait: bool) -> Option<Vec<u8>> {
    let id = item.online.as_deref().filter(|_| pack.is_built_in())?;
    let of = match pack.id.as_str() {
        PACK => online::Picture::Small,
        MATERIALS => online::Picture::Material,
        _ => return None,
    };
    online::picture(id, of, wait)
}

/// The items whose pictures are still to come, by their pack.
pub fn without_picture(library: &Library) -> Vec<(&Loaded, &Item)> {
    let away = |(p, i): &(&Loaded, &Item)| {
        i.online.is_some() && [PACK, MATERIALS].contains(&p.id.as_str()) && p.is_built_in()
    };
    library.items().filter(away).filter(|(p, i)| picture(p, i, false).is_none()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(id: &str, shelf: &str) -> Online {
        Online {
            id: id.into(),
            name: "One".into(),
            kind: "Wash basin".into(),
            shelf: shelf.into(),
            triangles: 12,
            size_m: [1.0, 2.0, 3.0],
            ..Default::default()
        }
    }

    #[test]
    fn what_only_the_website_has_stands_where_its_like_stands() {
        let ours = Library::open(None, None).packs;
        let known: Vec<Online> = [("supercar", "sports"), ("furniture-chair-slats", "furniture")]
            .iter()
            .map(|(id, shelf)| on(id, shelf))
            .collect();
        assert!(from_list(&known[..1], &ours).is_none(), "ours are not there twice");
        let mut list = known;
        let new = [
            ("new-racer", "sports", "vehicles/sports"),
            ("furniture-basin-double", "furniture", "furniture/bathroom"),
            ("furniture-lamp-arc", "furniture", "furniture/lamps"),
            ("street-crate", "street", "street/goods"),
            ("moon-base", "moons", "moons"),
        ];
        list.extend(new.iter().map(|(id, shelf, _)| on(id, shelf)));
        let pack = from_list(&list, &ours).unwrap();
        for (id, _, category) in new {
            let i = pack.pack.items.iter().find(|i| i.id == id).expect(id);
            assert_eq!(i.category, category);
            assert!(is(&pack, i) && i.tags.contains(&"basin".into()));
            assert_eq!(pack.licence(i), "CC0-1.0");
        }
    }

    #[test]
    fn every_material_of_the_program_is_on_the_shelf_with_its_picture() {
        let pack = materials();
        let all = bhippi_material::Library::built_in();
        assert_eq!(pack.pack.items.len(), all.materials.len());
        for i in &pack.pack.items {
            assert!(all.materials.contains_key(&i.id), "{} is no material", i.id);
            assert!(pack.picture(i).is_some(), "{} has no picture", i.id);
        }
    }
}

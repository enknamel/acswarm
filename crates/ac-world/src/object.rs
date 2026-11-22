//! Parsers for the object messages. Layouts follow ACE's
//! `WorldObject_Networking.SerializeCreateObject` and `PositionPack`.

use ac_net::wire::{Reader, Truncated};
use glam::{Quat, Vec3};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Truncated(#[from] Truncated),
    #[error("unsupported field: {0}")]
    Unsupported(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A cell id plus a frame local to that cell's landblock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub cell: u32,
    pub local: Vec3,
    pub rotation: Quat,
}

impl Position {
    /// A position with no rotation.
    pub fn new_flat(cell: u32, local: Vec3) -> Self {
        Position {
            cell,
            local,
            rotation: Quat::IDENTITY,
        }
    }

    /// The server's `w x y z` as a unit rotation. A zero or NaN one normalises to NaN, which
    /// blanks a camera built on it; ACE stores what a client sent (WorldObject_Properties.cs:799).
    pub fn rotation_of(w: f32, x: f32, y: f32, z: f32) -> Quat {
        let q = Quat::from_xyzw(x, y, z, w).normalize();
        if q.is_finite() {
            return q;
        }
        tracing::warn!("rotation w {w} x {x} y {y} z {z} is no rotation: taken as none");
        Quat::IDENTITY
    }

    /// `u32 cell, f32 x y z, f32 qw qx qy qz`.
    pub fn parse(r: &mut Reader) -> Result<Self> {
        let cell = r.u32()?;
        let local = Vec3::new(r.f32()?, r.f32()?, r.f32()?);
        let w = r.f32()?;
        let x = r.f32()?;
        let y = r.f32()?;
        let z = r.f32()?;
        Ok(Position {
            cell,
            local,
            rotation: Position::rotation_of(w, x, y, z),
        })
    }

    pub fn landblock(&self) -> u32 {
        self.cell & 0xFFFF_0000
    }

    pub fn is_indoors(&self) -> bool {
        (self.cell & 0xFFFF) >= 0x100
    }
}

pub mod physics_flags {
    pub const CSETUP: u32 = 0x1;
    pub const MTABLE: u32 = 0x2;
    pub const VELOCITY: u32 = 0x4;
    pub const ACCELERATION: u32 = 0x8;
    pub const OMEGA: u32 = 0x10;
    pub const PARENT: u32 = 0x20;
    pub const CHILDREN: u32 = 0x40;
    pub const OBJ_SCALE: u32 = 0x80;
    pub const FRICTION: u32 = 0x100;
    pub const ELASTICITY: u32 = 0x200;
    pub const TIMESTAMPS: u32 = 0x400;
    pub const STABLE: u32 = 0x800;
    pub const PETABLE: u32 = 0x1000;
    pub const DEFAULT_SCRIPT: u32 = 0x2000;
    pub const DEFAULT_SCRIPT_INTENSITY: u32 = 0x4000;
    pub const POSITION: u32 = 0x8000;
    pub const MOVEMENT: u32 = 0x10000;
    pub const ANIMATION_FRAME: u32 = 0x20000;
    pub const TRANSLUCENCY: u32 = 0x40000;
}

/// `PhysicsState` bit for things that stand still: furniture, a chest,
/// a statue. Nothing here relies on it -- what matters to a walk is
/// whether a thing is solid, not whether it moves -- but it is the bit
/// the retail client reads first, and worth naming beside the others.
pub const PHYSICS_STATE_STATIC: u32 = 0x1;
/// `PhysicsState` bit for things a character walks straight through:
/// an open door, a portal's swirl, a corpse, a hook's ghost item. The
/// retail client collided with nothing carrying it.
pub const PHYSICS_STATE_ETHEREAL: u32 = 0x4;
/// `PhysicsState` bit for things nothing collides with: a portal carrying it is never walked
/// into (PhysicsObj.cs:3348), only used (Portal.cs:269), as The Colosseum's.
pub const PHYSICS_STATE_IGNORE_COLLISIONS: u32 = 0x10;
/// `PhysicsState` bit that hides an object.
pub const PHYSICS_STATE_NO_DRAW: u32 = 0x20;
/// `PhysicsState` bit the server sets when the object's Setup carries
/// a physics BSP: the retail client collided with such a thing by its
/// parts' own geometry, and never by the Setup's cylinders or spheres.
pub const PHYSICS_STATE_HAS_PHYSICS_BSP: u32 = 0x10000;
/// `PhysicsState` bit for hidden (admin-invisible) objects.
pub const PHYSICS_STATE_HIDDEN: u32 = 0x4000;
/// `PhysicsState` bit the server sets on things it flies at a target:
/// spell projectiles, arrows, thrown weapons.
pub const PHYSICS_STATE_MISSILE: u32 = 0x40;
/// `PhysicsState` bit for things that fall: a lobbed spell (an arc)
/// or an arrow flies a ballistic path, a bolt a straight one.
pub const PHYSICS_STATE_GRAVITY: u32 = 0x400;

pub mod weenie_flags {
    pub const PLURAL_NAME: u32 = 0x1;
    pub const ITEMS_CAPACITY: u32 = 0x2;
    pub const CONTAINERS_CAPACITY: u32 = 0x4;
    pub const VALUE: u32 = 0x8;
    pub const USABLE: u32 = 0x10;
    pub const USE_RADIUS: u32 = 0x20;
    pub const MONARCH: u32 = 0x40;
    pub const UI_EFFECTS: u32 = 0x80;
    pub const AMMO_TYPE: u32 = 0x100;
    pub const COMBAT_USE: u32 = 0x200;
    pub const STRUCTURE: u32 = 0x400;
    pub const MAX_STRUCTURE: u32 = 0x800;
    pub const STACK_SIZE: u32 = 0x1000;
    pub const MAX_STACK_SIZE: u32 = 0x2000;
    pub const CONTAINER: u32 = 0x4000;
    pub const WIELDER: u32 = 0x8000;
    pub const VALID_LOCATIONS: u32 = 0x10000;
    pub const CURRENTLY_WIELDED_LOCATION: u32 = 0x20000;
    pub const PRIORITY: u32 = 0x40000;
    pub const TARGET_TYPE: u32 = 0x80000;
    pub const RADAR_BLIP_COLOR: u32 = 0x100000;
    pub const BURDEN: u32 = 0x200000;
    pub const SPELL: u32 = 0x400000;
    pub const RADAR_BEHAVIOR: u32 = 0x800000;
    pub const WORKMANSHIP: u32 = 0x1000000;
    pub const HOUSE_OWNER: u32 = 0x2000000;
    pub const HOUSE_RESTRICTIONS: u32 = 0x4000000;
    pub const PSCRIPT: u32 = 0x8000000;
    pub const HOOK_TYPE: u32 = 0x10000000;
    pub const HOOK_ITEM_TYPES: u32 = 0x20000000;
    pub const ICON_OVERLAY: u32 = 0x40000000;
    pub const MATERIAL_TYPE: u32 = 0x80000000;
    pub const INCLUDES_SECOND_HEADER: u32 = 0x0400_0000; // in ObjectDescriptionFlag
    pub const F2_ICON_UNDERLAY: u32 = 0x1;
    pub const F2_COOLDOWN: u32 = 0x2;
    pub const F2_COOLDOWN_DURATION: u32 = 0x4;
    pub const F2_PET_OWNER: u32 = 0x8;
}

/// Read a "packed dword of known type": the value is stored without the
/// type's high bits and re-added here.
fn packed_of_type(r: &mut Reader, ty: u32) -> Result<u32> {
    let v = r.packed_u32()?;
    Ok(if v != 0 && v & ty == 0 { v + ty } else { v })
}

#[derive(Debug, Clone)]
pub struct ObjectCreate {
    pub guid: u32,
    pub palette_id: u32,
    /// (sub palette id, offset/8, length/8)
    pub sub_palettes: Vec<(u32, u8, u8)>,
    pub texture_changes: Vec<(u8, u32, u32)>,
    pub anim_part_changes: Vec<(u8, u32)>,
    pub physics_flags: u32,
    pub physics_state: u32,
    pub placement: Option<u32>,
    pub position: Option<Position>,
    pub motion_table_id: u32,
    pub sound_table_id: u32,
    pub physics_table_id: u32,
    pub setup_id: u32,
    pub parent: Option<u32>,
    pub parent_location: u32,
    pub children: Vec<(u32, u32)>,
    pub scale: f32,
    pub translucency: f32,
    pub velocity: Vec3,
    pub name: String,
    pub weenie_class_id: u32,
    pub icon_id: u32,
    /// RenderSurface (0x06) drawn over the icon, or 0.
    pub icon_overlay: u32,
    /// RenderSurface (0x06) drawn under the icon, or 0.
    pub icon_underlay: u32,
    pub item_type: u32,
    pub object_desc_flags: u32,
    pub weenie_flags: u32,
    pub container: Option<u32>,
    pub wielder: Option<u32>,
    pub stack_size: u32,
    /// Base value in pyreals (vendor prices scale it).
    pub value: u32,
    pub spell_id: u32,
    /// ACE `MaterialType` (0x3D iron, 0x40 steel...), 0 when none.
    pub material: u32,
    /// Item workmanship 1..=10 (loot), 0 when none.
    pub workmanship: f32,
    /// Structure (uses left, salvage units) and its maximum, 0 unless sent.
    pub structure: u32,
    pub max_structure: u32,
    /// What ammunition it takes (a launcher) or is, from the header (see
    /// `fletching::ammo_type`), 0 unless sent.
    pub ammo_type: u32,
    /// What it is for in a fight, from the header (see
    /// `fletching::combat_use`), 0 unless sent.
    pub combat_use: u32,
    /// Largest stack of this item (1 for unstackable things).
    pub max_stack_size: u32,
    /// ACE `Usable`: how the item is used and on what (see `usable`).
    pub usable: u32,
    /// How near a use must be, edge to edge (metres; ACE `UseRadius`, 0.6 unsent).
    pub use_radius: Option<f32>,
    /// Burden units (weight), 0 unless sent.
    pub burden: u32,
    /// A container's item slots and side-pack slots (a player: the main
    /// pack and how many packs hang from it), 0 unless sent.
    pub items_capacity: u32,
    pub containers_capacity: u32,
    /// EquipMask bits the item can be wielded in.
    pub valid_locations: u32,
    pub wielded_location: u32,
    /// `ClothingPriority`, the CoverageMask: worn pieces whose masks overlap conflict
    /// (Creature_Equipment.cs:86-105); 0 for anything else.
    pub coverage: u32,
    pub no_draw: bool,
    /// The shared cooldown the item starts when used, and how long it
    /// lasts in seconds (a summoning essence's), 0 unless sent.
    pub cooldown_id: u32,
    pub cooldown_duration: f64,
    /// The player a summoned creature belongs to, 0 for anything else.
    pub pet_owner: u32,
}

/// The ObjDesc block: palette, texture and part swaps that dress a model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjDesc {
    pub palette_id: u32,
    pub sub_palettes: Vec<(u32, u8, u8)>,
    pub texture_changes: Vec<(u8, u32, u32)>,
    pub anim_part_changes: Vec<(u8, u32)>,
}

impl ObjDesc {
    pub fn parse(r: &mut Reader) -> Result<Self> {
        let _eleven = r.u8()?;
        let n_pal = r.u8()? as usize;
        let n_tex = r.u8()? as usize;
        let n_parts = r.u8()? as usize;
        let palette_id = if n_pal > 0 {
            packed_of_type(r, 0x0400_0000)?
        } else {
            0
        };
        let mut sub_palettes = Vec::with_capacity(n_pal);
        for _ in 0..n_pal {
            sub_palettes.push((packed_of_type(r, 0x0400_0000)?, r.u8()?, r.u8()?));
        }
        let mut texture_changes = Vec::with_capacity(n_tex);
        for _ in 0..n_tex {
            texture_changes.push((
                r.u8()?,
                packed_of_type(r, 0x0500_0000)?,
                packed_of_type(r, 0x0500_0000)?,
            ));
        }
        let mut anim_part_changes = Vec::with_capacity(n_parts);
        for _ in 0..n_parts {
            anim_part_changes.push((r.u8()?, packed_of_type(r, 0x0100_0000)?));
        }
        r.align4()?;
        Ok(ObjDesc {
            palette_id,
            sub_palettes,
            texture_changes,
            anim_part_changes,
        })
    }
}

/// ObjDescEvent (0xF625): an object's new look after (un)equipping.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjDescEvent {
    pub guid: u32,
    pub desc: ObjDesc,
    pub instance_seq: u16,
    pub visual_seq: u16,
}

impl ObjDescEvent {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let guid = r.u32()?;
        let desc = ObjDesc::parse(&mut r)?;
        Ok(ObjDescEvent {
            guid,
            desc,
            instance_seq: r.u16()?,
            visual_seq: r.u16()?,
        })
    }
}

/// The weenie header: the game-data half of an ObjectCreate, also sent on
/// its own for vendor stock (SerializeGameDataOnly).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeenieDesc {
    pub name: String,
    pub weenie_class_id: u32,
    pub icon_id: u32,
    pub item_type: u32,
    pub object_desc_flags: u32,
    pub weenie_flags: u32,
    pub value: u32,
    pub stack_size: u32,
    pub container: Option<u32>,
    pub wielder: Option<u32>,
    pub valid_locations: u32,
    pub wielded_location: u32,
    /// `ClothingPriority`, sent under the `PRIORITY` flag (WorldObject_Networking.cs:141-142).
    pub coverage: u32,
    pub icon_overlay: u32,
    pub icon_underlay: u32,
    /// Spell a scroll teaches / an item casts, or 0.
    pub spell_id: u32,
    /// ACE `MaterialType` (0x3D iron, 0x40 steel...), 0 when none.
    pub material: u32,
    /// Item workmanship 1..=10 (loot), 0 when none.
    pub workmanship: f32,
    /// Structure (uses left, salvage units) and its maximum, 0 unless sent.
    pub structure: u32,
    pub max_structure: u32,
    /// What ammunition it takes (a launcher) or is, from the header (see
    /// `fletching::ammo_type`), 0 unless sent.
    pub ammo_type: u32,
    /// What it is for in a fight, from the header (see
    /// `fletching::combat_use`), 0 unless sent.
    pub combat_use: u32,
    /// Largest stack of this item (1 for unstackable things).
    pub max_stack_size: u32,
    /// ACE `Usable`: how the item is used and on what (see `usable`).
    pub usable: u32,
    /// How near a use must be, edge to edge (metres; ACE `UseRadius`, 0.6 unsent).
    pub use_radius: Option<f32>,
    /// Burden units (weight), 0 unless sent.
    pub burden: u32,
    /// A container's item slots and side-pack slots (a player: the main
    /// pack and how many packs hang from it), 0 unless sent.
    pub items_capacity: u32,
    pub containers_capacity: u32,
    /// The shared cooldown the item starts when used and its length in
    /// seconds, 0 unless sent.
    pub cooldown_id: u32,
    pub cooldown_duration: f64,
    /// The player a summoned creature belongs to, 0 for anything else.
    pub pet_owner: u32,
}

impl WeenieDesc {
    pub fn parse(r: &mut Reader) -> Result<Self> {
        use weenie_flags::*;
        let weenie_flags = r.u32()?;
        let name = r.string16()?;
        let weenie_class_id = r.packed_u32()?;
        let icon_id = packed_of_type(r, 0x0600_0000)?;
        let item_type = r.u32()?;
        let object_desc_flags = r.u32()?;
        r.align4()?;
        let weenie_flags2 = if object_desc_flags & INCLUDES_SECOND_HEADER != 0 {
            r.u32()?
        } else {
            0
        };
        if weenie_flags & PLURAL_NAME != 0 {
            r.string16()?;
        }
        let items_capacity = if weenie_flags & ITEMS_CAPACITY != 0 {
            r.u8()? as u32
        } else {
            0
        };
        let containers_capacity = if weenie_flags & CONTAINERS_CAPACITY != 0 {
            r.u8()? as u32
        } else {
            0
        };
        let ammo_type = if weenie_flags & AMMO_TYPE != 0 {
            r.u16()? as u32
        } else {
            0
        };
        let value = if weenie_flags & VALUE != 0 {
            r.u32()?
        } else {
            0
        };
        let usable = if weenie_flags & USABLE != 0 {
            r.u32()?
        } else {
            0
        };
        let use_radius = if weenie_flags & USE_RADIUS != 0 {
            Some(r.f32()?)
        } else {
            None
        };
        if weenie_flags & TARGET_TYPE != 0 {
            r.u32()?;
        }
        if weenie_flags & UI_EFFECTS != 0 {
            r.u32()?;
        }
        let combat_use = if weenie_flags & COMBAT_USE != 0 {
            r.u8()? as u32
        } else {
            0
        };
        let structure = if weenie_flags & STRUCTURE != 0 {
            r.u16()? as u32
        } else {
            0
        };
        let max_structure = if weenie_flags & MAX_STRUCTURE != 0 {
            r.u16()? as u32
        } else {
            0
        };
        let stack_size = if weenie_flags & STACK_SIZE != 0 {
            r.u16()? as u32
        } else {
            1
        };
        let max_stack_size = if weenie_flags & MAX_STACK_SIZE != 0 {
            (r.u16()? as u32).max(1)
        } else {
            1
        };
        let container = if weenie_flags & CONTAINER != 0 {
            Some(r.u32()?).filter(|&c| c != 0)
        } else {
            None
        };
        let wielder = if weenie_flags & WIELDER != 0 {
            Some(r.u32()?).filter(|&c| c != 0)
        } else {
            None
        };
        let valid_locations = if weenie_flags & VALID_LOCATIONS != 0 {
            r.u32()?
        } else {
            0
        };
        let wielded_location = if weenie_flags & CURRENTLY_WIELDED_LOCATION != 0 {
            r.u32()?
        } else {
            0
        };
        let coverage = if weenie_flags & PRIORITY != 0 {
            r.u32()?
        } else {
            0
        };
        if weenie_flags & RADAR_BLIP_COLOR != 0 {
            r.u8()?;
        }
        if weenie_flags & RADAR_BEHAVIOR != 0 {
            r.u8()?;
        }
        if weenie_flags & PSCRIPT != 0 {
            r.u16()?;
        }
        let workmanship = if weenie_flags & WORKMANSHIP != 0 {
            r.f32()?
        } else {
            0.0
        };
        let burden = if weenie_flags & BURDEN != 0 {
            r.u16()? as u32
        } else {
            0
        };
        let spell_id = if weenie_flags & SPELL != 0 {
            r.u16()? as u32
        } else {
            0
        };
        if weenie_flags & HOUSE_OWNER != 0 {
            r.u32()?;
        }
        if weenie_flags & HOUSE_RESTRICTIONS != 0 {
            // RestrictionDB (a house's door/storage): version, open flag,
            // monarch guid, then a PackableHashTable of (guid, permission).
            let _version = r.u32()?;
            let _open = r.u32()?;
            let _monarch = r.u32()?;
            let n = r.u16()?;
            let _buckets = r.u16()?;
            for _ in 0..n {
                r.u32()?;
                r.u32()?;
            }
        }
        if weenie_flags & HOOK_ITEM_TYPES != 0 {
            r.u32()?;
        }
        if weenie_flags & MONARCH != 0 {
            r.u32()?;
        }
        if weenie_flags & HOOK_TYPE != 0 {
            r.u16()?;
        }
        let icon_overlay = if weenie_flags & ICON_OVERLAY != 0 {
            packed_of_type(r, 0x0600_0000)?
        } else {
            0
        };
        let icon_underlay = if weenie_flags2 & F2_ICON_UNDERLAY != 0 {
            packed_of_type(r, 0x0600_0000)?
        } else {
            0
        };
        let material = if weenie_flags & MATERIAL_TYPE != 0 {
            r.u32()?
        } else {
            0
        };
        let cooldown_id = if weenie_flags2 & F2_COOLDOWN != 0 {
            r.u32()?
        } else {
            0
        };
        let cooldown_duration = if weenie_flags2 & F2_COOLDOWN_DURATION != 0 {
            r.f64()?
        } else {
            0.0
        };
        let pet_owner = if weenie_flags2 & F2_PET_OWNER != 0 {
            r.u32()?
        } else {
            0
        };
        // The server pads the description to a dword (ACE WriteWeenieDesc
        // ends with Align); vendor stock lists pack them back to back.
        r.align4()?;

        Ok(WeenieDesc {
            name,
            weenie_class_id,
            icon_id,
            item_type,
            object_desc_flags,
            weenie_flags,
            value,
            stack_size,
            container,
            wielder,
            valid_locations,
            wielded_location,
            coverage,
            icon_overlay,
            icon_underlay,
            spell_id,
            material,
            workmanship,
            ammo_type,
            combat_use,
            structure,
            max_structure,
            max_stack_size,
            usable,
            use_radius,
            burden,
            items_capacity,
            containers_capacity,
            cooldown_id,
            cooldown_duration,
            pet_owner,
        })
    }
}

/// A shelf that never empties. The server sends -1 for one, and the
/// count is unpacked out of the low 24 bits of a word, so what arrives
/// is this rather than `u32::MAX` -- which is why nobody should test
/// for it by hand (see [`VendorItem::in_stock`]).
pub const UNLIMITED_STACK: u32 = 0x00FF_FFFF;

/// ApproachVendor (game event 0x0062): a vendor's terms and stock.
#[derive(Debug, Clone, PartialEq)]
pub struct VendorItem {
    /// Prototype guid to name in Buy; -1 stack means unlimited supply.
    pub guid: u32,
    pub stack: u32,
    pub desc: WeenieDesc,
}

impl VendorItem {
    /// How many the counter has, or `None` when its shelf never
    /// empties. Most of a vendor's stock is the latter.
    pub fn in_stock(&self) -> Option<u32> {
        (self.stack != UNLIMITED_STACK).then_some(self.stack)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApproachVendor {
    pub vendor: u32,
    pub item_types: u32,
    pub min_value: u32,
    pub max_value: u32,
    pub magical: bool,
    /// Price multipliers applied to an item's value: `buy_rate` is what the
    /// vendor pays when buying from us, `sell_rate` what it charges.
    pub buy_rate: f32,
    pub sell_rate: f32,
    pub alt_currency: u32,
    pub alt_amount: u32,
    pub alt_name: String,
    pub items: Vec<VendorItem>,
}

impl ApproachVendor {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let vendor = r.u32()?;
        let item_types = r.u32()?;
        let min_value = r.u32()?;
        let max_value = r.u32()?;
        let magical = r.u32()? != 0;
        let buy_rate = r.f32()?;
        let sell_rate = r.f32()?;
        let alt_currency = r.u32()?;
        let alt_amount = r.u32()?;
        let alt_name = r.string16()?;
        let n = r.u32()? as usize;
        let mut items = Vec::with_capacity(n.min(512));
        for _ in 0..n {
            let packed = r.u32()?;
            let guid = r.u32()?;
            let desc = WeenieDesc::parse(&mut r)?;
            items.push(VendorItem {
                guid,
                stack: packed & 0x00FF_FFFF,
                desc,
            });
        }
        Ok(ApproachVendor {
            vendor,
            item_types,
            min_value,
            max_value,
            magical,
            buy_rate,
            sell_rate,
            alt_currency,
            alt_amount,
            alt_name,
            items,
        })
    }
}

impl ObjectCreate {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let guid = r.u32()?;

        // Model data (ObjDesc).
        let ObjDesc {
            palette_id,
            sub_palettes,
            texture_changes,
            anim_part_changes,
        } = ObjDesc::parse(&mut r)?;

        // Physics data.
        use physics_flags::*;
        let physics_flags = r.u32()?;
        let physics_state = r.u32()?;
        let mut placement = None;
        if physics_flags & MOVEMENT != 0 {
            let len = r.u32()? as usize;
            if len > 0 {
                r.bytes(len)?;
                let _autonomous = r.u32()?;
            }
        } else if physics_flags & ANIMATION_FRAME != 0 {
            placement = Some(r.u32()?);
        }
        let position = if physics_flags & POSITION != 0 {
            Some(Position::parse(&mut r)?)
        } else {
            None
        };
        let motion_table_id = if physics_flags & MTABLE != 0 {
            r.u32()?
        } else {
            0
        };
        let sound_table_id = if physics_flags & STABLE != 0 {
            r.u32()?
        } else {
            0
        };
        let physics_table_id = if physics_flags & PETABLE != 0 {
            r.u32()?
        } else {
            0
        };
        let setup_id = if physics_flags & CSETUP != 0 {
            r.u32()?
        } else {
            0
        };
        let (mut parent, mut parent_location) = (None, 0);
        if physics_flags & PARENT != 0 {
            parent = Some(r.u32()?).filter(|&p| p != 0);
            parent_location = r.u32()?;
        }
        let mut children = Vec::new();
        if physics_flags & CHILDREN != 0 {
            let n = r.u32()?;
            for _ in 0..n {
                children.push((r.u32()?, r.u32()?));
            }
        }
        let scale = if physics_flags & OBJ_SCALE != 0 {
            r.f32()?
        } else {
            1.0
        };
        if physics_flags & FRICTION != 0 {
            r.f32()?;
        }
        if physics_flags & ELASTICITY != 0 {
            r.f32()?;
        }
        let translucency = if physics_flags & TRANSLUCENCY != 0 {
            r.f32()?
        } else {
            0.0
        };
        let mut velocity = Vec3::ZERO;
        if physics_flags & VELOCITY != 0 {
            velocity = Vec3::new(r.f32()?, r.f32()?, r.f32()?);
        }
        if physics_flags & ACCELERATION != 0 {
            r.bytes(12)?;
        }
        if physics_flags & OMEGA != 0 {
            r.bytes(12)?;
        }
        if physics_flags & DEFAULT_SCRIPT != 0 {
            r.u32()?;
        }
        if physics_flags & DEFAULT_SCRIPT_INTENSITY != 0 {
            r.f32()?;
        }
        r.bytes(9 * 2)?; // sequences
        r.align4()?;

        // Weenie data.
        let WeenieDesc {
            name,
            weenie_class_id,
            icon_id,
            item_type,
            object_desc_flags,
            weenie_flags,
            value,
            stack_size,
            container,
            wielder,
            valid_locations,
            wielded_location,
            coverage,
            icon_overlay,
            icon_underlay,
            spell_id,
            material,
            workmanship,
            ammo_type,
            combat_use,
            structure,
            max_structure,
            max_stack_size,
            usable,
            use_radius,
            burden,
            items_capacity,
            containers_capacity,
            cooldown_id,
            cooldown_duration,
            pet_owner,
        } = WeenieDesc::parse(&mut r)?;
        Ok(ObjectCreate {
            guid,
            palette_id,
            sub_palettes,
            texture_changes,
            anim_part_changes,
            physics_flags,
            physics_state,
            placement,
            position,
            motion_table_id,
            sound_table_id,
            physics_table_id,
            setup_id,
            parent: parent.or(wielder).or(container),
            parent_location,
            children,
            scale,
            translucency,
            velocity,
            name,
            weenie_class_id,
            icon_id,
            icon_overlay,
            icon_underlay,
            item_type,
            object_desc_flags,
            weenie_flags,
            container,
            wielder,
            stack_size,
            value,
            spell_id,
            material,
            workmanship,
            ammo_type,
            combat_use,
            structure,
            max_structure,
            max_stack_size,
            usable,
            use_radius,
            burden,
            items_capacity,
            containers_capacity,
            valid_locations,
            wielded_location,
            coverage,
            cooldown_id,
            cooldown_duration,
            pet_owner,
            no_draw: physics_state & (PHYSICS_STATE_NO_DRAW | PHYSICS_STATE_HIDDEN) != 0,
        })
    }
}

/// UpdatePosition (0xF748): guid + PositionPack.
#[derive(Debug, Clone)]
pub struct UpdatePosition {
    pub guid: u32,
    pub flags: u32,
    pub position: Position,
    pub velocity: Vec3,
    pub placement: Option<u32>,
    /// The object's teleport sequence: the server counts it up when it
    /// moves the object itself (a portal, a recall, a forced position).
    pub teleport_seq: u16,
    /// The forced-position sequence, counted up when the server puts the
    /// object somewhere against its own reported movement.
    pub force_seq: u16,
}

impl UpdatePosition {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let guid = r.u32()?;
        let flags = r.u32()?;
        let cell = r.u32()?;
        let local = Vec3::new(r.f32()?, r.f32()?, r.f32()?);
        let w = if flags & 0x08 == 0 { r.f32()? } else { 0.0 };
        let x = if flags & 0x10 == 0 { r.f32()? } else { 0.0 };
        let y = if flags & 0x20 == 0 { r.f32()? } else { 0.0 };
        let z = if flags & 0x40 == 0 { r.f32()? } else { 0.0 };
        let velocity = if flags & 0x01 != 0 {
            Vec3::new(r.f32()?, r.f32()?, r.f32()?)
        } else {
            Vec3::ZERO
        };
        let placement = if flags & 0x02 != 0 {
            Some(r.u32()?)
        } else {
            None
        };
        // instance, position, teleport, force-position sequences (u16 each)
        let _instance = r.u16()?;
        let _position_seq = r.u16()?;
        let teleport_seq = r.u16()?;
        let force_seq = r.u16()?;
        Ok(UpdatePosition {
            guid,
            flags,
            position: Position {
                cell,
                local,
                rotation: Position::rotation_of(w, x, y, z),
            },
            velocity,
            placement,
            teleport_seq,
            force_seq,
        })
    }
}

/// Motion commands relevant to remote animation.
pub mod motion_cmd {
    pub const READY: u32 = 0x4100_0003;
    pub const WALK_FORWARD: u32 = 0x4500_0005;
    pub const RUN_FORWARD: u32 = 0x4400_0007;
    /// A beast's cast windup, held as its forward motion until the spell leaves (ACE
    /// Monster_Magic.cs:215, launched at :169 before the post-cast motion).
    pub const CAST_SPELL: u32 = 0x4000_00D3;

    /// Whether forward motion `forward` (low 16 bits, as carried) is a spell windup: CastSpell,
    /// or a humanoid's cast gesture MagicBlast..=MagicPray (Monster_Magic.cs:256).
    pub fn is_casting(forward: u32) -> bool {
        let c = forward & 0xFFFF;
        c == CAST_SPELL & 0xFFFF || (0x2B..=0x39).contains(&c)
    }
}

/// A movement target from a MoveTo* movement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MoveTarget {
    Position { cell: u32, local: Vec3 },
    Object(u32),
}

/// MovementEvent (0xF74C, "UpdateMotion"): the server's description of what
/// an object is doing: its stance and forward/sidestep/turn commands, or a
/// move-to / turn-to instruction.
#[derive(Debug, Clone, PartialEq)]
pub struct MovementEvent {
    pub guid: u32,
    pub instance_seq: u16,
    pub movement_seq: u16,
    pub autonomous: bool,
    pub movement_type: u8,
    pub motion_flags: u8,
    /// Stance (low 16 bits of the MotionStance id).
    pub style: u16,
    pub forward: u32,
    pub forward_speed: f32,
    pub sidestep: u32,
    pub sidestep_speed: f32,
    pub turn: u32,
    pub turn_speed: f32,
    /// One-shot motions (emotes, attacks): (command, sequence, speed).
    pub commands: Vec<(u16, u16, f32)>,
    /// Where the server is walking the object (MoveToObject,
    /// MoveToPosition). Only a walk has one.
    pub target: Option<MoveTarget>,
    /// What a TurnToObject turns the object to face. A turn is no walk
    /// and leaves `target` empty.
    pub turn_to: Option<u32>,
    pub run_rate: f32,
    pub desired_heading: Option<f32>,
}

impl MovementEvent {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let guid = r.u32()?;
        let instance_seq = r.u16()?;
        let movement_seq = r.u16()?;
        let _server_control_seq = r.u16()?;
        let autonomous = r.u8()? != 0;
        r.align4()?;
        let movement_type = r.u8()?;
        let motion_flags = r.u8()?;
        let style = r.u16()?;
        let mut ev = MovementEvent {
            guid,
            instance_seq,
            movement_seq,
            autonomous,
            movement_type,
            motion_flags,
            style,
            forward: motion_cmd::READY,
            forward_speed: 1.0,
            sidestep: 0,
            sidestep_speed: 1.0,
            turn: 0,
            turn_speed: 1.0,
            commands: Vec::new(),
            target: None,
            turn_to: None,
            run_rate: 1.0,
            desired_heading: None,
        };
        let move_params = |r: &mut Reader| -> Result<(u32, f32)> {
            let flags = r.u32()?;
            let _dist = r.f32()?;
            let _min = r.f32()?;
            let _fail = r.f32()?;
            let _speed = r.f32()?;
            let _threshold = r.f32()?;
            let heading = r.f32()?;
            Ok((flags, heading))
        };
        let turn_params = |r: &mut Reader| -> Result<f32> {
            let _flags = r.u32()?;
            let _speed = r.f32()?;
            Ok(r.f32()?)
        };
        match movement_type {
            0 => {
                // InterpretedMotionState
                let packed = r.u32()?;
                let flags = packed & 0x7F;
                let n_cmds = (packed >> 7) as usize;
                if flags & 0x1 != 0 {
                    ev.style = r.u16()?;
                }
                if flags & 0x2 != 0 {
                    ev.forward = r.u16()? as u32;
                }
                if flags & 0x8 != 0 {
                    ev.sidestep = r.u16()? as u32;
                }
                if flags & 0x20 != 0 {
                    ev.turn = r.u16()? as u32;
                }
                if flags & 0x4 != 0 {
                    ev.forward_speed = r.f32()?;
                }
                if flags & 0x10 != 0 {
                    ev.sidestep_speed = r.f32()?;
                }
                if flags & 0x40 != 0 {
                    ev.turn_speed = r.f32()?;
                }
                for _ in 0..n_cmds {
                    ev.commands.push((r.u16()?, r.u16()?, r.f32()?));
                }
                r.align4()?;
                if motion_flags & 0x1 != 0 {
                    let _sticky = r.u32()?;
                }
            }
            6 => {
                let target = r.u32()?;
                let _cell = r.u32()?;
                let _origin = Vec3::new(r.f32()?, r.f32()?, r.f32()?);
                let (_, heading) = move_params(&mut r)?;
                ev.run_rate = r.f32()?;
                ev.target = Some(MoveTarget::Object(target));
                ev.desired_heading = Some(heading);
                ev.forward = motion_cmd::RUN_FORWARD;
            }
            7 => {
                let cell = r.u32()?;
                let local = Vec3::new(r.f32()?, r.f32()?, r.f32()?);
                let (_, heading) = move_params(&mut r)?;
                ev.run_rate = r.f32()?;
                ev.target = Some(MoveTarget::Position { cell, local });
                ev.desired_heading = Some(heading);
                ev.forward = motion_cmd::RUN_FORWARD;
            }
            8 => {
                // TurnToObject: turning on the spot to face something. ACE
                // sends it for a use of something already in reach, and
                // says nothing more when the turn is done. It is no walk,
                // so it leaves `target` empty. Read as a walk to the corpse
                // just used, it kept the client standing aside for the
                // server for twelve seconds, and the walk to the next
                // corpse went nowhere.
                let target = r.u32()?;
                let _heading_of_target = r.f32()?;
                ev.desired_heading = Some(turn_params(&mut r)?);
                ev.turn_to = Some(target);
            }
            9 => {
                ev.desired_heading = Some(turn_params(&mut r)?);
            }
            _ => {}
        }
        Ok(ev)
    }
}

/// A property update for one object: the Public* messages carry the
/// guid after the sequence byte, the Private* ones (our own character)
/// carry none and `guid` is 0. ACE's property ids are in
/// [`property_int`], [`property_bool`], [`property_did`] and
/// [`property_iid`].
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyUpdate<T> {
    pub guid: u32,
    pub key: u32,
    pub value: T,
}

impl<T> PropertyUpdate<T> {
    fn read(body: &[u8], public: bool, value: impl Fn(&mut Reader) -> Result<T>) -> Result<Self> {
        let mut r = Reader::new(body);
        let _seq = r.u8()?;
        let guid = if public { r.u32()? } else { 0 };
        let key = r.u32()?;
        let value = value(&mut r)?;
        Ok(PropertyUpdate { guid, key, value })
    }
}

impl PropertyUpdate<i32> {
    /// PublicUpdatePropertyInt (0x02CE): `u8 seq, u32 guid, u32 key, i32`.
    pub fn parse_public_int(body: &[u8]) -> Result<Self> {
        Self::read(body, true, |r| Ok(r.i32()?))
    }
}

impl PropertyUpdate<i64> {
    /// PublicUpdatePropertyInt64 (0x02D0): `u8 seq, u32 guid, u32 key, i64`.
    pub fn parse_public_int64(body: &[u8]) -> Result<Self> {
        Self::read(body, true, |r| Ok(r.u64()? as i64))
    }
}

impl PropertyUpdate<bool> {
    /// PublicUpdatePropertyBool (0x02D2): `u8 seq, u32 guid, u32 key, u32 0/1`.
    pub fn parse_public_bool(body: &[u8]) -> Result<Self> {
        Self::read(body, true, |r| Ok(r.u32()? != 0))
    }
    /// PrivateUpdatePropertyBool (0x02D1): `u8 seq, u32 key, u32 0/1`.
    pub fn parse_private_bool(body: &[u8]) -> Result<Self> {
        Self::read(body, false, |r| Ok(r.u32()? != 0))
    }
}

impl PropertyUpdate<f64> {
    /// PublicUpdatePropertyFloat (0x02D4): `u8 seq, u32 guid, u32 key, f64`.
    pub fn parse_public_float(body: &[u8]) -> Result<Self> {
        Self::read(body, true, |r| Ok(r.f64()?))
    }
    /// PrivateUpdatePropertyFloat (0x02D3): `u8 seq, u32 key, f64`.
    pub fn parse_private_float(body: &[u8]) -> Result<Self> {
        Self::read(body, false, |r| Ok(r.f64()?))
    }
}

impl PropertyUpdate<u32> {
    /// PublicUpdatePropertyDataID (0x02D8): `u8 seq, u32 guid, u32 key, u32`.
    pub fn parse_public_did(body: &[u8]) -> Result<Self> {
        Self::read(body, true, |r| Ok(r.u32()?))
    }
    /// PrivateUpdatePropertyDataID (0x02D7) and
    /// PrivateUpdatePropertyInstanceID (0x02D9): `u8 seq, u32 key, u32`.
    pub fn parse_private_u32(body: &[u8]) -> Result<Self> {
        Self::read(body, false, |r| Ok(r.u32()?))
    }
}

impl PropertyUpdate<String> {
    /// PublicUpdatePropertyString (0x02D6): `u8 seq, u32 key, u32 guid,
    /// align, string16`. The key comes before the guid here.
    pub fn parse_public_string(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let _seq = r.u8()?;
        let key = r.u32()?;
        let guid = r.u32()?;
        r.align4()?;
        let value = r.string16()?;
        Ok(PropertyUpdate { guid, key, value })
    }
}

/// ACE `PropertyInt` ids the world applies to objects.
pub mod property_int {
    /// `ClothingPriority`, the coverage a reduction tool leaves (Tailoring.cs:459).
    pub const CLOTHING_PRIORITY: u32 = 4;
    /// EquipMask bits it can be worn in; a reduction tool narrows it (Tailoring.cs:405-445).
    pub const VALID_LOCATIONS: u32 = 9;
    /// EquipMask of where a wielded item sits; 0 when unwielded.
    pub const CURRENT_WIELDED_LOCATION: u32 = 10;
    pub const UI_EFFECTS: u32 = 18;
    /// Uses left on a healing kit or lockpick.
    pub const STRUCTURE: u32 = 92;
    pub const MAX_STRUCTURE: u32 = 91;
    pub const RADAR_BLIP_COLOR: u32 = 95;
    /// ACE `PlayerKillerStatus`: NPK 2, PK 4, Unprotected (a creature)
    /// 8, Free 0x20, PKLite 0x40.
    pub const PLAYER_KILLER_STATUS: u32 = 134;
}

/// ACE `PropertyBool` ids the world applies to objects.
pub mod property_bool {
    pub const OPEN: u32 = 2;
    pub const LOCKED: u32 = 3;
    pub const UI_HIDDEN: u32 = 24;
    /// Our own: the server does not require spell components.
    pub const SPELL_COMPONENTS_REQUIRED: u32 = 68;
    pub const AFK: u32 = 110;
}

/// ACE `PropertyDataId` ids.
pub mod property_did {
    pub const SETUP: u32 = 1;
    pub const MOTION_TABLE: u32 = 2;
    pub const ICON: u32 = 8;
}

/// ACE `PropertyInstanceId` ids.
pub mod property_iid {
    pub const CONTAINER: u32 = 2;
    pub const WIELDER: u32 = 3;
    pub const CURRENT_COMBAT_TARGET: u32 = 8;
    /// Our own: the last thing that hit us.
    pub const CURRENT_ATTACKER: u32 = 11;
}

/// ACE `PlayerKillerStatus` values (PublicUpdatePropertyInt 134).
pub mod pk_status {
    pub const NPK: u32 = 0x02;
    pub const PK: u32 = 0x04;
    pub const UNPROTECTED: u32 = 0x08;
    pub const FREE: u32 = 0x20;
    pub const PK_LITE: u32 = 0x40;
}

/// VectorUpdate (0xF74E): an object's velocity and spin changed without
/// a new position (something pushed, a projectile deflected).
#[derive(Debug, Clone, PartialEq)]
pub struct VectorUpdate {
    pub guid: u32,
    pub velocity: Vec3,
    pub omega: Vec3,
    pub instance_seq: u16,
    pub vector_seq: u16,
}

impl VectorUpdate {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        Ok(VectorUpdate {
            guid: r.u32()?,
            velocity: Vec3::new(r.f32()?, r.f32()?, r.f32()?),
            omega: Vec3::new(r.f32()?, r.f32()?, r.f32()?),
            instance_seq: r.u16()?,
            vector_seq: r.u16()?,
        })
    }
}

/// ParentEvent (0xF749): `child` is now carried by `parent` at a
/// ParentLocation (1 right hand, 2 left hand, 3 shield, 7 left weapon,
/// ...) with a Placement.
#[derive(Debug, Clone, PartialEq)]
pub struct ParentEvent {
    pub parent: u32,
    pub child: u32,
    pub location: u32,
    pub placement: u32,
    pub instance_seq: u16,
    pub position_seq: u16,
}

impl ParentEvent {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        Ok(ParentEvent {
            parent: r.u32()?,
            child: r.u32()?,
            location: r.u32()?,
            placement: r.u32()?,
            instance_seq: r.u16()?,
            position_seq: r.u16()?,
        })
    }
}

/// PickupEvent (0xF74A): an object left the ground (someone picked it
/// up, or a wielded item is being described); `(guid, instance seq,
/// position seq)`.
pub fn parse_pickup_event(body: &[u8]) -> Result<(u32, u16, u16)> {
    let mut r = Reader::new(body);
    Ok((r.u32()?, r.u16()?, r.u16()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac_net::wire::Writer;

    #[test]
    fn weenie_header_keeps_the_coverage() {
        // Leggings: ValidLocations, then ClothingPriority (WorldObject_Networking.cs:136-142).
        let mut w = Writer::new();
        w.u32(weenie_flags::VALID_LOCATIONS | weenie_flags::PRIORITY)
            .string16("Leggings")
            .packed_u32(1234)
            .packed_u32(0x1000)
            .u32(2)
            .u32(0)
            .align4()
            .u32(0x6400)
            .u32(0xB00);
        let bytes = w.finish();
        let desc = WeenieDesc::parse(&mut Reader::new(&bytes)).unwrap();
        assert_eq!((desc.valid_locations, desc.coverage), (0x6400, 0xB00));
    }

    #[test]
    fn a_position_update_with_every_rotation_part_zero_turns_nothing() {
        // ACE leaves out each part that is zero (PositionPack.cs:75-82): flags 0x08..0x40 all set.
        let mut w = Writer::new();
        w.u32(0x5000_0001).u32(0x78).u32(0xA9B4_0019);
        w.f32(84.0).f32(7.1).f32(94.0);
        w.u16(1).u16(2).u16(3).u16(4);
        let up = UpdatePosition::parse(&w.finish()).unwrap();
        assert_eq!(up.position.rotation, Quat::IDENTITY);
        let nan = Position::rotation_of(f32::NAN, 0.0, 0.0, 1.0);
        assert_eq!(nan, Quat::IDENTITY);
        let quarter = Position::rotation_of(0.5f32.sqrt(), 0.0, 0.0, 0.5f32.sqrt());
        assert!(quarter.abs_diff_eq(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), 1e-6));
    }
}

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::ui::CalculatedClip;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[cfg(target_os = "android")]
fn storage_root() -> PathBuf { PathBuf::from("/storage/emulated/0") }

#[cfg(not(target_os = "android"))]
fn storage_root() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from).or_else(|| std::env::current_dir().ok()).unwrap_or_else(|| PathBuf::from("."))
}

const ARCHIVE: [&str; 10] = [".zip", ".7z", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst", ".tgz", ".apk"];
const IMAGE: [&str; 5] = [".png", ".jpg", ".jpeg", ".webp", ".gif"];
const AUDIO: [&str; 4] = [".mp3", ".wav", ".ogg", ".flac"];
const VIDEO: [&str; 4] = [".mp4", ".mkv", ".webm", ".mov"];

#[derive(Component)]
pub struct ScreenRoot;

#[derive(Component)]
pub struct List;

#[derive(Component)]
pub enum Action {
    Launch,
    Parent,
    Open(usize),
    Unavailable,
}

#[derive(Component)]
pub struct Weight(usize);

enum Target<'a> {
    Root,
    Parent,
    Path(&'a Path),
}

#[derive(Resource)]
pub struct Explorer {
    active: bool,
    root: PathBuf,
    path: PathBuf,
    entries: Vec<Entry>,
    message: String,
    revision: u64,
    sizes: HashMap<usize, u64>,
    weigher: Arc<Mutex<Vec<(usize, u64)>>>,
}

struct Entry {
    raw_name: OsString,
    name: String,
    category: u8,
    sort_key: String,
    size: u64,
}

impl Explorer {
    pub fn new() -> Self {
        let root = storage_root();
        Self {
            active: false,
            path: root.clone(),
            root,
            entries: Vec::new(),
            message: String::new(),
            revision: 0,
            sizes: HashMap::new(),
            weigher: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn navigate(&mut self, target: Target<'_>) {
        let parent;
        let path: &Path = match target {
            Target::Root => &self.root,
            Target::Parent => {
                parent = self.path.parent()
                    .filter(|candidate| candidate.starts_with(&self.root))
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| self.root.clone());
                &parent
            }
            Target::Path(candidate) => candidate,
        };
        match std::fs::read_dir(path) {
            Ok(directory) => {
                let mut entries = Vec::with_capacity(directory.size_hint().0);
                for item in directory.flatten() {
                    let Ok(kind) = item.file_type() else { continue };
                    let raw_name = item.file_name();
                    let name = raw_name.to_string_lossy().into_owned();
                    let sort_key = name.to_lowercase();
                    let category = if kind.is_dir() { 1 } else if archive(&sort_key) { 0 } else { 2 };
                    let size = if kind.is_file() { item.metadata().map_or(0, |value| value.len()) } else { 0 };
                    entries.push(Entry { raw_name, name, category, sort_key, size });
                }
                entries.sort_unstable_by(|a, b| a.category.cmp(&b.category)
                    .then_with(|| a.sort_key.cmp(&b.sort_key))
                    .then_with(|| a.name.cmp(&b.name)));
                self.path = path.to_path_buf();
                self.entries = entries;
                self.message.clear();
                self.weigh_entries();
            }
            Err(error) => self.message = format!("Cannot open {}: {}", path.display(), error),
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn weigh_entries(&mut self) {
        self.sizes.clear();
        let queue = Arc::new(Mutex::new(Vec::new()));
        self.weigher = Arc::clone(&queue);
        let jobs: Vec<(usize, OsString)> = self.entries.iter().enumerate()
            .filter(|(_, entry)| entry.category == 1)
            .map(|(index, entry)| (index, entry.raw_name.clone()))
            .collect();
        if jobs.is_empty() { return; }
        let base = self.path.clone();
        std::thread::spawn(move || {
            for (index, raw) in jobs {
                queue.lock().unwrap().push((index, weigh(&base.join(raw))));
            }
        });
    }
}

fn weigh(root: &Path) -> u64 {
    let (mut total, mut stack) = (0u64, vec![root.to_path_buf()]);
    while let Some(directory) = stack.pop() {
        let Ok(items) = std::fs::read_dir(directory) else { continue };
        for item in items.flatten() {
            let Ok(kind) = item.file_type() else { continue };
            if kind.is_dir() { stack.push(item.path()); }
            else if kind.is_file() { total += item.metadata().map_or(0, |value| value.len()); }
        }
    }
    total
}

fn archive(name: &str) -> bool {
    ARCHIVE.iter().any(|suffix| name.ends_with(suffix))
}

fn kind_of(entry: &Entry) -> u8 {
    if entry.category != 2 { return entry.category; }
    if IMAGE.iter().any(|suffix| entry.sort_key.ends_with(suffix)) { return 3; }
    if AUDIO.iter().any(|suffix| entry.sort_key.ends_with(suffix)) { return 4; }
    if VIDEO.iter().any(|suffix| entry.sort_key.ends_with(suffix)) { return 5; }
    2
}

pub fn input(
    touches: Res<Touches>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    actions: Query<(&Action, &ComputedNode, &UiGlobalTransform, Option<&CalculatedClip>)>,
    mut scroll: Query<(&mut ScrollPosition, &ComputedNode, &UiGlobalTransform), With<List>>,
    mut wheel: MessageReader<MouseWheel>,
    mut explorer: ResMut<Explorer>,
) {
    let Ok(window) = windows.single() else { return };
    let scale = window.scale_factor();
    if let Ok((mut position, node, transform)) = scroll.single_mut() {
        let max_y = ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0);
        for touch in touches.iter() {
            if node.contains_point(*transform, touch.start_position() * scale) {
                position.0.y = (position.0.y - touch.delta().y).clamp(0.0, max_y);
            }
        }
        for event in wheel.read() {
            let factor = if event.unit == MouseScrollUnit::Line { 36.0 } else { 1.0 };
            position.0.y = (position.0.y - event.y * factor).clamp(0.0, max_y);
        }
    }
    let point = touches.iter_just_released().find(|touch| touch.distance().length_squared() < 144.0).map(|touch| touch.position())
        .or_else(|| if mouse.just_released(MouseButton::Left) { window.cursor_position() } else { None });
    let Some(point) = point.map(|p| p * scale) else { return };
    for (action, node, transform, clip) in &actions {
        if !node.contains_point(*transform, point) || clip.is_some_and(|clip| !clip.contains_point(point)) { continue; }
        match action {
            Action::Launch => { explorer.active = true; explorer.navigate(Target::Root); }
            Action::Parent => explorer.navigate(Target::Parent),
            Action::Open(index) => {
                if let Some(entry) = explorer.entries.get(*index) {
                    let path = explorer.path.join(&entry.raw_name);
                    explorer.navigate(Target::Path(&path));
                }
            }
            Action::Unavailable => { explorer.message = "External file opening is not supported.".into(); explorer.revision = explorer.revision.wrapping_add(1); }
        }
        break;
    }
}

pub fn redraw(
    mut commands: Commands,
    mut explorer: ResMut<Explorer>,
    roots: Query<Entity, With<ScreenRoot>>,
    mut cells: Query<(&Weight, &mut Text)>,
    mut seen: Local<u64>,
) {
    let fresh: Vec<(usize, u64)> = explorer.weigher.lock()
        .map(|mut queue| std::mem::take(&mut *queue))
        .unwrap_or_default();
    if !fresh.is_empty() {
        let mut changed = Vec::with_capacity(fresh.len());
        for (index, bytes) in fresh {
            if explorer.sizes.insert(index, bytes).map_or(true, |old| old != bytes) { changed.push(index); }
        }
        for (cell, mut text) in &mut cells {
            if changed.contains(&cell.0) {
                if let Some(&bytes) = explorer.sizes.get(&cell.0) { *text = Text::new(format_size(bytes).as_str()); }
            }
        }
    }
    if !explorer.active || *seen == explorer.revision { return; }
    *seen = explorer.revision;
    for entity in &roots { commands.entity(entity).despawn(); }
    commands.spawn((ScreenRoot, Node {
        width: percent(100), height: percent(100), padding: UiRect::all(px(16)), ..default()
    })).with_children(|screen| {
        screen.spawn((Node {
            width: percent(100), height: percent(100), flex_direction: FlexDirection::Column,
            border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(18)), overflow: Overflow::clip(), ..default()
        }, BackgroundColor(Color::srgb(0.065, 0.065, 0.065)), BorderColor::all(Color::srgb(0.19, 0.19, 0.19))))
        .with_children(|panel| {
            panel.spawn((Action::Parent, Node {
                width: percent(100), min_height: px(42), align_items: AlignItems::Center,
                padding: UiRect::axes(px(24), px(10)), border: UiRect::bottom(px(1)), ..default()
            }, BackgroundColor(Color::srgb(0.09, 0.09, 0.09)), BorderColor::all(Color::srgb(0.16, 0.16, 0.16))))
                .with_children(|crumb| { label(crumb, &explorer.path.to_string_lossy(), 13.0, Color::srgb(0.82, 0.82, 0.82)); });
            panel.spawn((Node { width: percent(100), min_height: px(70), align_items: AlignItems::Center, padding: UiRect::axes(px(24), px(10)), column_gap: px(12), border: UiRect::bottom(px(1)), ..default() }, BorderColor::all(Color::srgb(0.16, 0.16, 0.16))))
                .with_children(|header| {
                    tile(header, 1, 40.0);
                    header.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, row_gap: px(2), ..default() })
                        .with_children(|brand| { label(brand, "Explorer", 20.0, Color::srgb(0.94, 0.94, 0.94)); label(brand, "Files and folders", 11.0, Color::srgb(0.55, 0.55, 0.55)); });
                });
            panel.spawn(Node { width: percent(100), flex_grow: 1.0, min_height: px(0), flex_direction: FlexDirection::Column, padding: UiRect::axes(px(24), px(14)), row_gap: px(12), ..default() })
            .with_children(|body| {
                body.spawn((Node { width: percent(100), flex_grow: 1.0, min_height: px(0), flex_direction: FlexDirection::Column, border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(12)), overflow: Overflow::clip(), ..default() }, BackgroundColor(Color::srgb(0.055, 0.055, 0.055)), BorderColor::all(Color::srgb(0.18, 0.18, 0.18))))
                .with_children(|table| {
                    table.spawn((Node { width: percent(100), min_height: px(38), align_items: AlignItems::Center, padding: UiRect::axes(px(16), px(4)), border: UiRect::bottom(px(1)), ..default() }, BackgroundColor(Color::srgb(0.095, 0.095, 0.095)), BorderColor::all(Color::srgb(0.18, 0.18, 0.18))))
                        .with_children(|heading| { cell(heading, "NAME", 0.0, true, 11.0, Color::srgb(0.51, 0.51, 0.51)); size_cell(heading, "SIZE", 11.0, None); });
                    table.spawn((List, ScrollPosition(Vec2::ZERO), Node { width: percent(100), flex_grow: 1.0, min_height: px(0), flex_direction: FlexDirection::Column, overflow: Overflow::scroll_y(), ..default() }))
                    .with_children(|list| {
                        for (index, entry) in explorer.entries.iter().enumerate() {
                            let action = if entry.category == 1 { Action::Open(index) } else { Action::Unavailable };
                            let size = if entry.category == 1 {
                                explorer.sizes.get(&index).map_or_else(String::new, |&bytes| format_size(bytes))
                            } else { format_size(entry.size) };
                            let kind = kind_of(entry);
                            list.spawn((action, Node { width: percent(100), min_height: px(54), align_items: AlignItems::Center, padding: UiRect::axes(px(16), px(7)), column_gap: px(12), border: UiRect::bottom(px(1)), ..default() }, BorderColor::all(Color::srgb(0.13, 0.13, 0.13))))
                            .with_children(|row| { tile(row, kind, 36.0); cell(row, &entry.name, 0.0, true, 14.0, Color::srgb(0.88, 0.88, 0.88)); size_cell(row, &size, 12.0, Some(index)); });
                        }
                    });
                });
                if !explorer.message.is_empty() { label(body, &explorer.message, 12.0, Color::srgb(0.70, 0.70, 0.70)); }
            });
        });
    });
}

fn tile(parent: &mut ChildSpawnerCommands, category: u8, dimension: f32) {
    parent.spawn((Node { width: px(dimension), height: px(dimension), flex_shrink: 0.0, align_items: AlignItems::Center, justify_content: JustifyContent::Center, border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(10)), ..default() }, BackgroundColor(Color::srgb(0.12, 0.12, 0.12)), BorderColor::all(Color::srgb(0.24, 0.24, 0.24))))
        .with_children(|tile| { icon(tile, category); });
}

fn icon(parent: &mut ChildSpawnerCommands, category: u8) {
    if category == 5 { label(parent, ">", 17.0, Color::srgb(0.75, 0.75, 0.75)); return; }
    if category == 4 { label(parent, "#", 17.0, Color::srgb(0.75, 0.75, 0.75)); return; }
    parent.spawn((Node { width: px(18), height: px(if category == 1 { 14 } else { 18 }), flex_shrink: 0.0, border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(3)), ..default() }, BorderColor::all(Color::srgb(0.70, 0.70, 0.70))))
        .with_children(|shape| {
            if category == 1 {
                shape.spawn((Node { position_type: PositionType::Absolute, left: px(2), top: px(-4), width: px(7), height: px(4), border: UiRect::top(px(1)), ..default() }, BorderColor::all(Color::srgb(0.70, 0.70, 0.70))));
            } else if category == 0 {
                shape.spawn((Node { width: px(2), height: px(10), margin: UiRect::left(px(7)), ..default() }, BackgroundColor(Color::srgb(0.70, 0.70, 0.70))));
            } else if category == 3 {
                shape.spawn((Node { width: px(4), height: px(4), margin: UiRect::all(px(3)), border_radius: BorderRadius::MAX, ..default() }, BackgroundColor(Color::srgb(0.70, 0.70, 0.70))));
            }
        });
}

fn cell(parent: &mut ChildSpawnerCommands, text: &str, width: f32, grow: bool, size: f32, color: Color) {
    parent.spawn(Node { width: if grow { px(0) } else { px(width) }, flex_grow: if grow { 1.0 } else { 0.0 }, flex_shrink: 1.0, overflow: Overflow::clip(), ..default() })
        .with_children(|node| { label(node, text, size, color); });
}

fn size_cell(parent: &mut ChildSpawnerCommands, text: &str, size: f32, weight: Option<usize>) {
    parent.spawn(Node { width: px(100), flex_shrink: 0.0, justify_content: JustifyContent::FlexEnd, ..default() })
        .with_children(|node| {
            let mut entity = node.spawn((Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(Color::srgb(0.58, 0.58, 0.58))));
            if let Some(index) = weight { entity.insert(Weight(index)); }
        });
}

fn label(parent: &mut ChildSpawnerCommands, text: &str, size: f32, color: Color) {
    parent.spawn((Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color)));
}

fn format_size(size: u64) -> String {
    if size < 1024 { format!("{size} B") } else if size < 1024 * 1024 { format!("{:.1} KB", size as f64 / 1024.0) } else if size < 1024 * 1024 * 1024 { format!("{:.1} MB", size as f64 / 1048576.0) } else { format!("{:.1} GB", size as f64 / 1073741824.0) }
}

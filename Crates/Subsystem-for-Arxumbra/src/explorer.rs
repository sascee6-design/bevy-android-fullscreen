use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::ui::CalculatedClip;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[cfg(target_os = "android")]
fn storage_root() -> PathBuf { PathBuf::from("/storage/emulated/0") }

#[cfg(not(target_os = "android"))]
fn storage_root() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from).or_else(|| std::env::current_dir().ok()).unwrap_or_else(|| PathBuf::from("."))
}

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

#[derive(Resource)]
pub struct Explorer {
    active: bool,
    root: PathBuf,
    path: PathBuf,
    entries: Vec<Entry>,
    message: String,
    revision: u64,
}

struct Entry {
    raw_name: OsString,
    name: String,
    category: u8,
    sort_key: String,
    size: u64,
    modified: Option<u64>,
}

impl Explorer {
    pub fn new() -> Self {
        let root = storage_root();
        Self { active: false, path: root.clone(), root, entries: Vec::new(), message: String::new(), revision: 0 }
    }

    fn navigate(&mut self, path: &Path) {
        match std::fs::read_dir(path) {
            Ok(directory) => {
                let mut entries = Vec::new();
                for item in directory.flatten() {
                    let Ok(kind) = item.file_type() else { continue };
                    let raw_name = item.file_name();
                    let name = raw_name.to_string_lossy().into_owned();
                    let sort_key = name.to_lowercase();
                    let category = if kind.is_dir() { 1 } else if archive(&sort_key) { 0 } else { 2 };
                    let metadata = if kind.is_symlink() { None } else { item.metadata().ok() };
                    let size = metadata.as_ref().filter(|_| kind.is_file()).map_or(0, |value| value.len());
                    let modified = metadata.and_then(|value| value.modified().ok()).and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok()).map(|value| value.as_secs());
                    entries.push(Entry { raw_name, name, category, sort_key, size, modified });
                }
                entries.sort_unstable_by(|a, b| a.category.cmp(&b.category).then_with(|| a.sort_key.cmp(&b.sort_key)).then_with(|| a.name.cmp(&b.name)));
                self.path = path.to_path_buf();
                self.entries = entries;
                self.message.clear();
            }
            Err(error) => self.message = format!("Cannot open {}: {}", path.display(), error),
        }
        self.revision = self.revision.wrapping_add(1);
    }
}

fn archive(name: &str) -> bool {
    [".zip", ".7z", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst", ".tgz", ".apk"].iter().any(|ext| name.ends_with(ext))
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
            Action::Launch => { explorer.active = true; let root = explorer.root.clone(); explorer.navigate(&root); }
            Action::Parent => { let root = &explorer.root; let path = explorer.path.parent().filter(|parent| parent.starts_with(root)).unwrap_or(root).to_path_buf(); explorer.navigate(&path); }
            Action::Open(index) => { if let Some(entry) = explorer.entries.get(*index) { let path = explorer.path.join(&entry.raw_name); explorer.navigate(&path); } },
            Action::Unavailable => { explorer.message = "External file opening is not supported.".into(); explorer.revision = explorer.revision.wrapping_add(1); }
        }
        break;
    }
}

pub fn redraw(mut commands: Commands, explorer: Res<Explorer>, roots: Query<Entity, With<ScreenRoot>>, mut seen: Local<u64>) {
    if !explorer.active || *seen == explorer.revision { return; }
    *seen = explorer.revision;
    for entity in &roots { commands.entity(entity).despawn(); }
    let mut counts = [0usize; 3];
    for entry in &explorer.entries { counts[entry.category as usize] += 1; }
    commands.spawn((ScreenRoot, Node {
        width: percent(100), height: percent(100), padding: UiRect::all(px(16)), ..default()
    })).with_children(|screen| {
        screen.spawn((Node {
            width: percent(100), height: percent(100), flex_direction: FlexDirection::Column,
            border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(10)), overflow: Overflow::clip(), ..default()
        }, BackgroundColor(Color::srgb(0.035, 0.035, 0.035)), BorderColor::all(Color::srgb(0.20, 0.20, 0.20))))
        .with_children(|panel| {
            panel.spawn(Node { width: percent(100), min_height: px(72), align_items: AlignItems::Center, padding: UiRect::axes(px(18), px(8)), column_gap: px(20), ..default() })
            .with_children(|header| {
                label(header, "Explorer", 22.0, Color::WHITE);
                header.spawn((Action::Parent, Node { padding: UiRect::axes(px(12), px(8)), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(5)), ..default() }, BackgroundColor(Color::srgb(0.16, 0.16, 0.16)), BorderColor::all(Color::srgb(0.25, 0.25, 0.25))))
                    .with_children(|button| { label(button, "<  Up", 16.0, Color::WHITE); });
                label(header, &explorer.path.to_string_lossy(), 16.0, Color::srgb(0.72, 0.72, 0.72));
            });
            panel.spawn((Node { width: percent(100), min_height: px(42), padding: UiRect::axes(px(24), px(4)), align_items: AlignItems::Center, border: UiRect::vertical(px(1)), ..default() }, BackgroundColor(Color::srgb(0.09, 0.09, 0.09)), BorderColor::all(Color::srgb(0.16, 0.16, 0.16))))
                .with_children(|heading| {
                    cell(heading, "NAME v", 0.0, true, 13.0, Color::srgb(0.52, 0.52, 0.52));
                    cell(heading, "MODIFIED", 170.0, false, 13.0, Color::srgb(0.52, 0.52, 0.52));
                    cell(heading, "SIZE", 100.0, false, 13.0, Color::srgb(0.52, 0.52, 0.52));
                });
            panel.spawn((List, ScrollPosition(Vec2::ZERO), Node { width: percent(100), flex_grow: 1.0, min_height: px(0), flex_direction: FlexDirection::Column, overflow: Overflow::scroll_y(), ..default() }))
            .with_children(|list| {
                for (index, entry) in explorer.entries.iter().enumerate() {
                    let action = if entry.category == 1 { Action::Open(index) } else { Action::Unavailable };
                    let size = if entry.category == 1 { String::new() } else { format_size(entry.size) };
                    let modified = entry.modified.map(format_date).unwrap_or_else(|| "-".to_owned());
                    list.spawn((action, Node { width: percent(100), min_height: px(38), align_items: AlignItems::Center, padding: UiRect::axes(px(24), px(4)), column_gap: px(12), border: UiRect::bottom(px(1)), ..default() }, BorderColor::all(Color::srgb(0.13, 0.13, 0.13))))
                        .with_children(|row| {
                            icon(row, entry.category);
                            cell(row, &entry.name, 0.0, true, 15.0, Color::srgb(0.88, 0.88, 0.88));
                            cell(row, &modified, 170.0, false, 14.0, Color::srgb(0.58, 0.58, 0.58));
                            cell(row, &size, 100.0, false, 14.0, Color::srgb(0.58, 0.58, 0.58));
                        });
                }
            });
            panel.spawn((Node { width: percent(100), min_height: px(38), padding: UiRect::axes(px(18), px(6)), align_items: AlignItems::Center, border: UiRect::top(px(1)), ..default() }, BorderColor::all(Color::srgb(0.16, 0.16, 0.16))))
                .with_children(|footer| {
                    let text = if explorer.message.is_empty() { format!("{} archives, {} folders, {} files", counts[0], counts[1], counts[2]) } else { explorer.message.clone() };
                    label(footer, &text, 13.0, Color::srgb(0.53, 0.53, 0.53));
                });
        });
    });
}

fn icon(parent: &mut ChildSpawnerCommands, category: u8) {
    parent.spawn((Node { width: px(18), height: px(if category == 1 { 14 } else { 18 }), flex_shrink: 0.0, border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(3)), ..default() }, BorderColor::all(Color::srgb(0.63, 0.63, 0.63))))
        .with_children(|shape| {
            if category == 0 {
                shape.spawn((Node { width: px(2), height: px(10), margin: UiRect::left(px(7)), ..default() }, BackgroundColor(Color::srgb(0.63, 0.63, 0.63))));
            }
        });
}

fn cell(parent: &mut ChildSpawnerCommands, text: &str, width: f32, grow: bool, size: f32, color: Color) {
    parent.spawn(Node { width: if grow { px(0) } else { px(width) }, flex_grow: if grow { 1.0 } else { 0.0 }, flex_shrink: 1.0, overflow: Overflow::clip(), ..default() })
        .with_children(|node| { label(node, text, size, color); });
}

fn label(parent: &mut ChildSpawnerCommands, text: &str, size: f32, color: Color) {
    parent.spawn((Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color)));
}

fn format_date(seconds: u64) -> String {
    let days = (seconds / 86_400).min(2_932_896) as i64 + 719_468;
    let era = days / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn format_size(size: u64) -> String {
    if size < 1024 { format!("{size} B") } else if size < 1024 * 1024 { format!("{:.1} KB", size as f64 / 1024.0) } else if size < 1024 * 1024 * 1024 { format!("{:.1} MB", size as f64 / 1048576.0) } else { format!("{:.1} GB", size as f64 / 1073741824.0) }
}

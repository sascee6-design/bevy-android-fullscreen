use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::ui::CalculatedClip;
use std::path::{Path, PathBuf};

#[derive(Component)]
pub struct ScreenRoot;

#[derive(Component)]
pub struct List;

#[derive(Component)]
pub enum Action {
    Launch,
    Parent,
    Open(PathBuf),
    Unavailable,
}

#[derive(Resource)]
pub struct Explorer {
    active: bool,
    path: PathBuf,
    entries: Vec<Entry>,
    message: String,
    revision: u64,
}

struct Entry {
    path: PathBuf,
    name: String,
    category: u8,
    sort_key: String,
    size: u64,
}

impl Explorer {
    pub fn new() -> Self {
        Self { active: false, path: PathBuf::from("/"), entries: Vec::new(), message: String::new(), revision: 0 }
    }

    fn navigate(&mut self, path: &Path) {
        match std::fs::read_dir(path) {
            Ok(directory) => {
                let mut entries = Vec::new();
                for item in directory.flatten() {
                    let Ok(metadata) = item.metadata() else { continue };
                    let path = item.path();
                    let name = item.file_name().to_string_lossy().into_owned();
                    let category = if metadata.is_dir() { 1 } else if archive(&name) { 0 } else { 2 };
                    let sort_key = name.to_lowercase();
                    entries.push(Entry { path, name, category, sort_key, size: metadata.len() });
                }
                entries.sort_unstable_by(|a, b| a.category.cmp(&b.category).then_with(|| a.sort_key.cmp(&b.sort_key)).then_with(|| a.name.cmp(&b.name)));
                self.path = path.to_path_buf();
                self.entries = entries;
                self.message.clear();
            }
            Err(error) if path == Path::new("/") => {
                let mut candidates = vec![PathBuf::from("/system"), PathBuf::from("/proc"), PathBuf::from("/storage/emulated/0"), PathBuf::from("/sdcard")];
                #[cfg(target_os = "android")]
                if let Some(app) = bevy::android::ANDROID_APP.get() {
                    if let Some(path) = app.internal_data_path() { candidates.push(path); }
                    if let Some(path) = app.external_data_path() { candidates.push(path); }
                }
                let mut entries = Vec::new();
                for candidate in candidates {
                    if std::fs::read_dir(&candidate).is_err() || entries.iter().any(|entry: &Entry| entry.path == candidate) { continue; }
                    let name = candidate.to_string_lossy().into_owned();
                    entries.push(Entry { path: candidate, sort_key: name.to_lowercase(), name, category: 1, size: 0 });
                }
                entries.sort_unstable_by(|a, b| a.sort_key.cmp(&b.sort_key));
                self.path = path.to_path_buf();
                self.entries = entries;
                self.message = format!("Root access restricted ({error}); showing accessible locations.");
            }
            Err(error) => self.message = format!("Cannot open {}: {}", path.display(), error),
        }
        self.revision = self.revision.wrapping_add(1);
    }
}

fn archive(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".zip", ".7z", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst", ".tgz", ".apk"].iter().any(|ext| lower.ends_with(ext))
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
            Action::Launch => { explorer.active = true; explorer.navigate(Path::new("/")); }
            Action::Parent => { let path = explorer.path.parent().unwrap_or(Path::new("/")).to_path_buf(); explorer.navigate(&path); }
            Action::Open(path) => explorer.navigate(path),
            Action::Unavailable => { explorer.message = "Opening files externally is unavailable without Android system APIs.".into(); explorer.revision = explorer.revision.wrapping_add(1); }
        }
        break;
    }
}

pub fn redraw(mut commands: Commands, explorer: Res<Explorer>, roots: Query<Entity, With<ScreenRoot>>, mut seen: Local<u64>) {
    if !explorer.active || *seen == explorer.revision { return; }
    *seen = explorer.revision;
    for entity in &roots { commands.entity(entity).despawn(); }
    commands.spawn((ScreenRoot, Node {
        width: percent(100), height: percent(100), padding: UiRect::all(px(16)), ..default()
    })).with_children(|screen| {
        screen.spawn((Node {
            width: percent(100), height: percent(100), padding: UiRect::all(px(18)), flex_direction: FlexDirection::Column,
            border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(10)), row_gap: px(12), ..default()
        }, BackgroundColor(Color::srgb(0.065, 0.065, 0.065)), BorderColor::all(Color::srgb(0.20, 0.20, 0.20))))
        .with_children(|panel| {
            panel.spawn(Node { width: percent(100), min_height: px(42), align_items: AlignItems::Center, column_gap: px(16), ..default() })
            .with_children(|header| {
                label(header, "Explorer", 22.0, Color::WHITE);
                header.spawn((Action::Parent, Node { padding: UiRect::axes(px(12), px(8)), border_radius: BorderRadius::all(px(5)), ..default() }, BackgroundColor(Color::srgb(0.23, 0.23, 0.23))))
                    .with_children(|button| { label(button, "<  Up", 16.0, Color::WHITE); });
                label(header, &explorer.path.to_string_lossy(), 16.0, Color::srgb(0.75, 0.75, 0.75));
            });
            panel.spawn((Node { width: percent(100), height: px(1), ..default() }, BackgroundColor(Color::srgb(0.19, 0.19, 0.19))));
            panel.spawn(Node { width: percent(100), justify_content: JustifyContent::SpaceBetween, padding: UiRect::axes(px(8), px(4)), ..default() })
                .with_children(|heading| { label(heading, "NAME", 13.0, Color::srgb(0.48, 0.48, 0.48)); label(heading, "SIZE", 13.0, Color::srgb(0.48, 0.48, 0.48)); });
            panel.spawn((List, ScrollPosition(Vec2::ZERO), Node { width: percent(100), flex_grow: 1.0, min_height: px(0), flex_direction: FlexDirection::Column, overflow: Overflow::scroll_y(), ..default() }))
            .with_children(|list| {
                for entry in &explorer.entries {
                    let action = if entry.category == 1 { Action::Open(entry.path.clone()) } else { Action::Unavailable };
                    let icon = if entry.category == 0 { "[ZIP]" } else if entry.category == 1 { "[DIR]" } else { "[FILE]" };
                    let title = format!("{}  {}", icon, entry.name);
                    let size = if entry.category == 1 { String::new() } else { format_size(entry.size) };
                    list.spawn((action, Node { width: percent(100), min_height: px(40), align_items: AlignItems::Center, justify_content: JustifyContent::SpaceBetween, padding: UiRect::axes(px(8), px(4)), column_gap: px(8), ..default() }))
                        .with_children(|row| { label(row, &title, 15.0, Color::srgb(0.88, 0.88, 0.88)); label(row, &size, 13.0, Color::srgb(0.52, 0.52, 0.52)); });
                }
            });
            if !explorer.message.is_empty() { label(panel, &explorer.message, 14.0, Color::srgb(1.0, 0.55, 0.45)); }
        });
    });
}

fn label(parent: &mut ChildSpawnerCommands, text: &str, size: f32, color: Color) {
    parent.spawn((Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color)));
}

fn format_size(size: u64) -> String {
    if size < 1024 { format!("{size} B") } else if size < 1024 * 1024 { format!("{:.1} KB", size as f64 / 1024.0) } else if size < 1024 * 1024 * 1024 { format!("{:.1} MB", size as f64 / 1048576.0) } else { format!("{:.1} GB", size as f64 / 1073741824.0) }
}

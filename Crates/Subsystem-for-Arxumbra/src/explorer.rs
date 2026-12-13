use crate::style::{image_node_base, node_base, text_font_base, Icons};
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::math::Rot2;
use bevy::prelude::*;
use bevy::ui::{CalculatedClip, UiTransform};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const ARCHIVE: [&str; 10] = [
    ".zip", ".7z", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst", ".tgz", ".apk",
];
const IMAGE: [&str; 5] = [".png", ".jpg", ".jpeg", ".webp", ".gif"];
const AUDIO: [&str; 4] = [".mp3", ".wav", ".ogg", ".flac"];
const VIDEO: [&str; 4] = [".mp4", ".mkv", ".webm", ".mov"];

#[derive(Component)]
pub struct ScreenRoot;

#[derive(Component)]
pub struct List;

#[derive(Component)]
pub struct Weight(pub usize);

#[derive(Component)]
pub enum Action {
    Launch,
    Root,
    Go(usize),
    NewToggle,
    Create(u8),
    Select(usize),
    Pill(u8, usize),
}

pub struct Entry {
    raw_name: OsString,
    name: String,
    category: u8,
    sort_key: String,
    size: u64,
}

pub enum Target<'a> {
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
    menu: bool,
    selected: Option<usize>,
    clipboard: Option<(PathBuf, bool)>,
}

impl Explorer {
    pub fn new() -> Self {
        let root = if cfg!(target_os = "android") {
            PathBuf::from("/storage/emulated/0")
        } else {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"))
        };
        Self {
            active: false,
            path: root.clone(),
            root,
            entries: Vec::new(),
            message: String::new(),
            revision: 0,
            sizes: HashMap::new(),
            weigher: Arc::new(Mutex::new(Vec::new())),
            menu: false,
            selected: None,
            clipboard: None,
        }
    }

    fn navigate(&mut self, target: Target<'_>) {
        let parent;
        let path: &Path = match target {
            Target::Root => &self.root,
            Target::Parent => {
                parent = self
                    .path
                    .parent()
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
                    let category = if kind.is_dir() {
                        1
                    } else if archive(&sort_key) {
                        0
                    } else {
                        2
                    };
                    let size = if kind.is_file() {
                        item.metadata().map_or(0, |value| value.len())
                    } else {
                        0
                    };
                    entries.push(Entry {
                        raw_name,
                        name,
                        category,
                        sort_key,
                        size,
                    });
                }
                entries.sort_unstable_by(|a, b| {
                    a.category
                        .cmp(&b.category)
                        .then_with(|| a.sort_key.cmp(&b.sort_key))
                        .then_with(|| a.name.cmp(&b.name))
                });
                self.path = path.to_path_buf();
                self.entries = entries;
                self.message.clear();
                self.menu = false;
                self.selected = None;
                self.weigh_entries();
            }
            Err(error) => {
                self.message = format!("Cannot open {}: {}", path.display(), error);
            }
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn weigh_entries(&mut self) {
        self.sizes.clear();
        let queue = Arc::new(Mutex::new(Vec::new()));
        self.weigher = Arc::clone(&queue);
        let jobs: Vec<(usize, OsString)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.category == 1)
            .map(|(index, entry)| (index, entry.raw_name.clone()))
            .collect();
        if jobs.is_empty() {
            return;
        }
        let base = self.path.clone();
        std::thread::spawn(move || {
            for (index, raw) in jobs {
                queue.lock().unwrap().push((index, weigh(&base.join(raw))));
            }
        });
    }

    fn refresh(&mut self) {
        let path = self.path.clone();
        self.navigate(Target::Path(&path));
    }

    fn move_selection(&mut self, delta: i32) {
        if self.entries.is_empty() {
            self.selected = None;
            self.revision = self.revision.wrapping_add(1);
            return;
        }
        let last = self.entries.len() - 1;
        let next = match self.selected {
            Some(index) => (index as i32 + delta).clamp(0, last as i32) as usize,
            None if delta < 0 => last,
            None => 0,
        };
        self.selected = Some(next);
        self.revision = self.revision.wrapping_add(1);
    }

    fn open_selected(&mut self) {
        if let Some(index) = self.selected {
            self.open(index);
        }
    }

    fn open(&mut self, index: usize) {
        let destination = match self.entries.get(index) {
            Some(entry) if entry.category == 1 => self.path.join(&entry.raw_name),
            Some(_) => {
                self.message = "External file opening is not supported.".into();
                self.revision = self.revision.wrapping_add(1);
                return;
            }
            None => return,
        };
        self.navigate(Target::Path(&destination));
    }

    fn apply_pill(&mut self, kind: u8, index: usize) {
        match kind {
            0 => self.open(index),
            1 => {
                self.message = "Renaming requires a keyboard.".into();
                self.revision = self.revision.wrapping_add(1);
            }
            2 => {
                if let Some(entry) = self.entries.get(index) {
                    self.clipboard = Some((self.path.join(&entry.raw_name), false));
                    self.message = "Copied.".into();
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            3 => {
                if let Some(entry) = self.entries.get(index) {
                    self.clipboard = Some((self.path.join(&entry.raw_name), true));
                    self.message = "Cut.".into();
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            4 => self.paste(),
            5 => self.delete(index),
            _ => {}
        }
    }

    fn paste(&mut self) {
        let Some((source, cut)) = self.clipboard.clone() else {
            return;
        };
        let Some(name) = source.file_name().map(|part| part.to_os_string()) else {
            return;
        };
        let destination = self.path.join(name);
        if destination == source {
            self.message = "Cannot paste into itself.".into();
            self.revision = self.revision.wrapping_add(1);
            return;
        }
        if destination.exists() {
            self.message = "Destination already exists.".into();
            self.revision = self.revision.wrapping_add(1);
            return;
        }
        if cut {
            match fs::rename(&source, &destination) {
                Ok(()) => {
                    self.clipboard = None;
                    self.refresh();
                }
                Err(_) => match copy_entry(&source, &destination) {
                    Ok(()) => match remove_entry(&source) {
                        Ok(()) => {
                            self.clipboard = None;
                            self.refresh();
                        }
                        Err(error) => {
                            self.message = format!("Moved, but source kept: {error}");
                            self.refresh();
                        }
                    },
                    Err(error) => {
                        self.message = format!("Paste failed: {error}");
                        self.revision = self.revision.wrapping_add(1);
                    }
                },
            }
        } else {
            match copy_entry(&source, &destination) {
                Ok(()) => self.refresh(),
                Err(error) => {
                    self.message = format!("Paste failed: {error}");
                    self.revision = self.revision.wrapping_add(1);
                }
            }
        }
    }

    fn delete(&mut self, index: usize) {
        let destination = match self.entries.get(index) {
            Some(entry) => self.path.join(&entry.raw_name),
            None => return,
        };
        match remove_entry(&destination) {
            Ok(()) => self.refresh(),
            Err(error) => {
                self.message = format!("Delete failed: {error}");
                self.revision = self.revision.wrapping_add(1);
            }
        }
    }
}

fn weigh(root: &Path) -> u64 {
    let (mut total, mut stack) = (0u64, vec![root.to_path_buf()]);
    while let Some(directory) = stack.pop() {
        let Ok(items) = std::fs::read_dir(directory) else {
            continue;
        };
        for item in items.flatten() {
            let Ok(kind) = item.file_type() else { continue };
            if kind.is_dir() {
                stack.push(item.path());
            } else if kind.is_file() {
                total += item.metadata().map_or(0, |value| value.len());
            }
        }
    }
    total
}

fn archive(name: &str) -> bool {
    ARCHIVE.iter().any(|suffix| name.ends_with(suffix))
}

fn kind_of(entry: &Entry) -> u8 {
    if entry.category != 2 {
        return entry.category;
    }
    if IMAGE.iter().any(|suffix| entry.sort_key.ends_with(suffix)) {
        return 3;
    }
    if AUDIO.iter().any(|suffix| entry.sort_key.ends_with(suffix)) {
        return 4;
    }
    if VIDEO.iter().any(|suffix| entry.sort_key.ends_with(suffix)) {
        return 5;
    }
    2
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        let destination = to.join(item.file_name());
        if item.file_type()?.is_dir() {
            copy_tree(&item.path(), &destination)?;
        } else {
            fs::copy(item.path(), &destination)?;
        }
    }
    Ok(())
}

fn copy_entry(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        copy_tree(from, to)
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

fn remove_entry(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn create_entry(directory: &Path, kind: u8) -> Result<PathBuf, String> {
    let (name, folder) = match kind {
        0 => ("Archive", false),
        1 => ("Folder", true),
        2 => ("Text file", false),
        3 => ("Video", false),
        4 => ("Image", false),
        _ => ("Music", false),
    };
    for attempt in 1..1000 {
        let candidate = if attempt == 1 {
            name.to_string()
        } else {
            format!("{name} {attempt}")
        };
        let path = directory.join(&candidate);
        if folder {
            match fs::create_dir(&path) {
                Ok(()) => return Ok(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("Create failed: {error}")),
            }
        }
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Create failed: {error}")),
        }
    }
    Err("Too many entries with this name.".into())
}

pub fn input(
    touches: Res<Touches>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    actions: Query<(&Action, &ComputedNode, &UiGlobalTransform, Option<&CalculatedClip>)>,
    mut scroll: Query<(&mut ScrollPosition, &ComputedNode, &UiGlobalTransform), With<List>>,
    mut wheel: MessageReader<MouseWheel>,
    mut keyboard: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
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
            let factor = if event.unit == MouseScrollUnit::Line {
                36.0
            } else {
                1.0
            };
            position.0.y = (position.0.y + event.y * factor).clamp(0.0, max_y);
        }
    }
    for _ in keyboard.read() {}
    if explorer.active {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        if ctrl {
            if keys.just_pressed(KeyCode::KeyW) {
                explorer.move_selection(-1);
            }
            if keys.just_pressed(KeyCode::KeyS) {
                explorer.move_selection(1);
            }
            if keys.just_pressed(KeyCode::KeyA) {
                explorer.navigate(Target::Parent);
            }
            if keys.just_pressed(KeyCode::KeyD) {
                explorer.open_selected();
            }
            if keys.just_pressed(KeyCode::KeyE) {
                explorer.open_selected();
            }
        }
    }
    let point = touches
        .iter_just_released()
        .find(|touch| touch.distance().length_squared() < 144.0)
        .map(|touch| touch.position())
        .or_else(|| {
            if mouse.just_released(MouseButton::Left) {
                window.cursor_position()
            } else {
                None
            }
        });
    let Some(point) = point.map(|value| value * scale) else {
        return;
    };
    let mut chosen: Option<&Action> = None;
    let mut chosen_rank = 0;
    for (action, node, transform, clip) in &actions {
        if !node.contains_point(*transform, point)
            || clip.is_some_and(|clip| !clip.contains_point(point))
        {
            continue;
        }
        let rank = match action {
            Action::Create(_) | Action::Pill(_, _) | Action::NewToggle => 3,
            Action::Root | Action::Go(_) => 2,
            Action::Select(_) | Action::Launch => 1,
        };
        if rank >= chosen_rank {
            chosen = Some(action);
            chosen_rank = rank;
        }
    }
    let Some(action) = chosen else { return };
    match action {
        Action::Launch => {
            explorer.active = true;
            explorer.navigate(Target::Root);
        }
        Action::Root => explorer.navigate(Target::Root),
        Action::Go(level) => {
            let level = *level;
            let relative: Vec<OsString> = explorer
                .path
                .strip_prefix(&explorer.root)
                .map(|rest| {
                    rest.components()
                        .map(|component| component.as_os_str().to_os_string())
                        .collect()
                })
                .unwrap_or_default();
            if level < relative.len() {
                let mut next = explorer.root.clone();
                for part in &relative[..=level] {
                    next.push(part);
                }
                explorer.navigate(Target::Path(&next));
            }
        }
        Action::NewToggle => {
            explorer.menu = !explorer.menu;
            explorer.revision = explorer.revision.wrapping_add(1);
        }
        Action::Create(kind) => {
            let kind = *kind;
            explorer.menu = false;
            let directory = explorer.path.clone();
            match create_entry(&directory, kind) {
                Ok(_) => {
                    explorer.message.clear();
                    explorer.refresh();
                }
                Err(error) => {
                    explorer.message = error;
                    explorer.revision = explorer.revision.wrapping_add(1);
                }
            }
        }
        Action::Select(index) => {
            let index = *index;
            if explorer.selected == Some(index) {
                explorer.open(index);
            } else {
                explorer.selected = Some(index);
                explorer.revision = explorer.revision.wrapping_add(1);
            }
        }
        Action::Pill(kind, index) => {
            let kind = *kind;
            let index = *index;
            explorer.apply_pill(kind, index);
        }
    }
}

pub fn redraw(
    mut commands: Commands,
    mut explorer: ResMut<Explorer>,
    icons: Res<Icons>,
    roots: Query<Entity, With<ScreenRoot>>,
    mut cells: Query<(&Weight, &mut Text)>,
    mut seen: Local<u64>,
) {
    let fresh: Vec<(usize, u64)> = explorer
        .weigher
        .lock()
        .map(|mut queue| std::mem::take(&mut *queue))
        .unwrap_or_default();
    if !fresh.is_empty() {
        let mut changed = Vec::with_capacity(fresh.len());
        for (index, bytes) in fresh {
            if explorer
                .sizes
                .insert(index, bytes)
                .map_or(true, |old| old != bytes)
            {
                changed.push(index);
            }
        }
        for (cell, mut text) in &mut cells {
            if changed.contains(&cell.0) {
                if let Some(&bytes) = explorer.sizes.get(&cell.0) {
                    *text = Text::new(format_size(bytes).as_str());
                }
            }
        }
    }
    if !explorer.active || *seen == explorer.revision {
        return;
    }
    *seen = explorer.revision;
    for entity in &roots {
        commands.entity(entity).despawn();
    }
    let relative: Vec<String> = explorer
        .path
        .strip_prefix(&explorer.root)
        .map(|rest| {
            rest.components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let root_name = explorer
        .root
        .file_name()
        .map(|part| part.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".into());
    commands
        .spawn((
            ScreenRoot,
            Node {
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(12)),
                ..node_base()
            },
        ))
        .with_children(|screen| {
            screen
                .spawn((
                    Node {
                        width: percent(100),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Stretch,
                        padding: UiRect::axes(px(28), px(24)),
                        row_gap: px(18),
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(22)),
                        overflow: Overflow::clip(),
                        ..node_base()
                    },
                    BackgroundColor(Color::srgb(0.031, 0.031, 0.031)),
                    BorderColor::all(Color::srgb(0.102, 0.102, 0.102)),
                ))
                .with_children(|panel| {
                    panel
                        .spawn((
                            Node {
                                width: percent(100),
                                min_height: px(40),
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                ..node_base()
                            },
                        ))
                        .with_children(|header| {
                            header
                                .spawn((
                                    Node {
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        column_gap: px(12),
                                        ..node_base()
                                    },
                                ))
                                .with_children(|brand| {
                                    brand
                                        .spawn((
                                            Node {
                                                width: px(40),
                                                height: px(40),
                                                flex_shrink: 0.0,
                                                align_items: AlignItems::Center,
                                                justify_content: JustifyContent::Center,
                                                border: UiRect::all(px(1)),
                                                border_radius: BorderRadius::all(px(11)),
                                                ..node_base()
                                            },
                                            BackgroundColor(Color::srgb(0.051, 0.051, 0.051)),
                                            BorderColor::all(Color::srgb(0.141, 0.141, 0.141)),
                                        ))
                                        .with_children(|badge| {
                                            icon(
                                                badge,
                                                &icons.folder,
                                                18.0,
                                                Color::srgb(1.0, 1.0, 1.0),
                                            );
                                        });
                                    brand.spawn((
                                        Text::new("Explorer"),
                                        TextFont {
                                            font_size: FontSize::Px(22.0),
                                            weight: FontWeight(700),
                                            ..text_font_base()
                                        },
                                        TextColor(Color::srgb(1.0, 1.0, 1.0)),
                                    ));
                                });
                            header
                                .spawn((
                                    Node {
                                        margin: UiRect::left(px(22)),
                                        height: px(36),
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        ..node_base()
                                    },
                                ))
                                .with_children(|crumbs| {
                                    crumbs
                                        .spawn((
                                            Action::Root,
                                            Node {
                                                height: px(36),
                                                flex_shrink: 0.0,
                                                flex_direction: FlexDirection::Row,
                                                align_items: AlignItems::Center,
                                                padding: UiRect::axes(px(12), px(0)),
                                                border_radius: BorderRadius {
                                                    top_left: px(8).into(),
                                                    bottom_left: px(8).into(),
                                                    top_right: px(0).into(),
                                                    bottom_right: px(0).into(),
                                                },
                                                ..node_base()
                                            },
                                            BackgroundColor(Color::srgb(0.078, 0.078, 0.078)),
                                        ))
                                        .with_children(|segment| {
                                            icon(
                                                segment,
                                                &icons.home,
                                                15.0,
                                                Color::srgb(0.831, 0.831, 0.831),
                                            );
                                        });
                                    let total = relative.len();
                                    for (index, part) in relative.iter().enumerate() {
                                        let active = index + 1 == total;
                                        let mut segment = crumbs.spawn((
                                            Node {
                                                height: px(36),
                                                flex_shrink: 0.0,
                                                margin: UiRect::left(px(-8)),
                                                flex_direction: FlexDirection::Row,
                                                align_items: AlignItems::Center,
                                                padding: UiRect::axes(px(20), px(0)),
                                                ..node_base()
                                            },
                                            BackgroundColor(if active {
                                                Color::srgb(1.0, 1.0, 1.0)
                                            } else {
                                                Color::srgb(0.078, 0.078, 0.078)
                                            }),
                                        ));
                                        if !active {
                                            segment.insert(Action::Go(index));
                                        }
                                        segment.with_children(|segment| {
                                            segment.spawn((
                                                Text::new(part),
                                                TextFont {
                                                    font_size: FontSize::Px(13.5),
                                                    weight: if active {
                                                        FontWeight(600)
                                                    } else {
                                                        FontWeight(400)
                                                    },
                                                    ..text_font_base()
                                                },
                                                TextColor(if active {
                                                    Color::srgb(0.0, 0.0, 0.0)
                                                } else {
                                                    Color::srgb(0.722, 0.722, 0.722)
                                                }),
                                            ));
                                            segment.spawn((
                                                Node {
                                                    position_type: PositionType::Absolute,
                                                    left: px(-6),
                                                    top: px(12),
                                                    width: px(12),
                                                    height: px(12),
                                                    ..node_base()
                                                },
                                                BackgroundColor(Color::srgb(0.031, 0.031, 0.031)),
                                                UiTransform {
                                                    rotation: Rot2::from_sin_cos(
                                                        -0.70710678,
                                                        0.70710678,
                                                    ),
                                                    ..UiTransform::IDENTITY
                                                },
                                            ));
                                            segment.spawn((
                                                Node {
                                                    position_type: PositionType::Absolute,
                                                    left: px(2),
                                                    top: px(12),
                                                    width: px(12),
                                                    height: px(12),
                                                    ..node_base()
                                                },
                                                BackgroundColor(Color::srgb(0.078, 0.078, 0.078)),
                                                UiTransform {
                                                    rotation: Rot2::from_sin_cos(
                                                        -0.70710678,
                                                        0.70710678,
                                                    ),
                                                    ..UiTransform::IDENTITY
                                                },
                                            ));
                                        });
                                    }
                                    if total == 0 {
                                        crumbs
                                            .spawn((
                                                Node {
                                                    height: px(36),
                                                    flex_shrink: 0.0,
                                                    margin: UiRect::left(px(-8)),
                                                    flex_direction: FlexDirection::Row,
                                                    align_items: AlignItems::Center,
                                                    padding: UiRect::axes(px(20), px(0)),
                                                    ..node_base()
                                                },
                                                BackgroundColor(Color::srgb(1.0, 1.0, 1.0)),
                                            ))
                                            .with_children(|segment| {
                                                segment.spawn((
                                                    Text::new(&root_name),
                                                    TextFont {
                                                        font_size: FontSize::Px(13.5),
                                                        weight: FontWeight(600),
                                                        ..text_font_base()
                                                    },
                                                    TextColor(Color::srgb(0.0, 0.0, 0.0)),
                                                ));
                                                segment.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        left: px(-6),
                                                        top: px(12),
                                                        width: px(12),
                                                        height: px(12),
                                                        ..node_base()
                                                    },
                                                    BackgroundColor(Color::srgb(
                                                        0.031, 0.031, 0.031,
                                                    )),
                                                    UiTransform {
                                                        rotation: Rot2::from_sin_cos(
                                                            -0.70710678,
                                                            0.70710678,
                                                        ),
                                                        ..UiTransform::IDENTITY
                                                    },
                                                ));
                                                segment.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        left: px(2),
                                                        top: px(12),
                                                        width: px(12),
                                                        height: px(12),
                                                        ..node_base()
                                                    },
                                                    BackgroundColor(Color::srgb(0.078, 0.078, 0.078)),
                                                    UiTransform {
                                                        rotation: Rot2::from_sin_cos(
                                                            -0.70710678,
                                                            0.70710678,
                                                        ),
                                                        ..UiTransform::IDENTITY
                                                    },
                                                ));
                                            });
                                    }
                                });
                            header
                                .spawn((
                                    Action::NewToggle,
                                    Node {
                                        margin: UiRect::left(Val::Auto),
                                        height: px(38),
                                        flex_shrink: 0.0,
                                        padding: UiRect::axes(px(18), px(0)),
                                        border_radius: BorderRadius::all(px(19)),
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        column_gap: px(6),
                                        ..node_base()
                                    },
                                    BackgroundColor(Color::srgb(1.0, 1.0, 1.0)),
                                ))
                                .with_children(|button| {
                                    icon(button, &icons.plus, 14.0, Color::srgb(0.0, 0.0, 0.0));
                                    button.spawn((
                                        Text::new("New"),
                                        TextFont {
                                            font_size: FontSize::Px(13.5),
                                            weight: FontWeight(700),
                                            ..text_font_base()
                                        },
                                        TextColor(Color::srgb(0.0, 0.0, 0.0)),
                                    ));
                                });
                        });
                    panel
                        .spawn((
                            Node {
                                width: percent(100),
                                flex_grow: 1.0,
                                min_height: px(0),
                                flex_direction: FlexDirection::Column,
                                overflow: Overflow::clip(),
                                border_radius: BorderRadius::all(px(12)),
                                ..node_base()
                            },
                        ))
                        .with_children(|table| {
                            table
                                .spawn((
                                    Node {
                                        width: percent(100),
                                        min_height: px(34),
                                        padding: UiRect::axes(px(12), px(0)),
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        justify_content: JustifyContent::SpaceBetween,
                                        border: UiRect::bottom(px(1)),
                                        ..node_base()
                                    },
                                    BorderColor::all(Color::srgb(0.094, 0.094, 0.094)),
                                ))
                                .with_children(|heading| {
                                    heading
                                        .spawn((
                                            Node {
                                                flex_direction: FlexDirection::Row,
                                                align_items: AlignItems::Center,
                                                column_gap: px(8),
                                                ..node_base()
                                            },
                                        ))
                                        .with_children(|left| {
                                            icon(
                                                left,
                                                &icons.sort,
                                                12.0,
                                                Color::srgb(0.478, 0.478, 0.478),
                                            );
                                            left.spawn((
                                                Text::new("N A M E"),
                                                TextFont {
                                                    font_size: FontSize::Px(11.0),
                                                    ..text_font_base()
                                                },
                                                TextColor(Color::srgb(0.478, 0.478, 0.478)),
                                            ));
                                        });
                                    heading
                                        .spawn((
                                            Node {
                                                flex_direction: FlexDirection::Row,
                                                align_items: AlignItems::Center,
                                                column_gap: px(8),
                                                ..node_base()
                                            },
                                        ))
                                        .with_children(|right| {
                                            icon(
                                                right,
                                                &icons.cube,
                                                13.0,
                                                Color::srgb(0.478, 0.478, 0.478),
                                            );
                                            right.spawn((
                                                Text::new("S I Z E"),
                                                TextFont {
                                                    font_size: FontSize::Px(11.0),
                                                    ..text_font_base()
                                                },
                                                TextColor(Color::srgb(0.478, 0.478, 0.478)),
                                            ));
                                        });
                                });
                            table
                                .spawn((
                                    List,
                                    ScrollPosition(Vec2::ZERO),
                                    Node {
                                        width: percent(100),
                                        flex_grow: 1.0,
                                        min_height: px(0),
                                        flex_direction: FlexDirection::Column,
                                        row_gap: px(4),
                                        overflow: Overflow::scroll_y(),
                                        ..node_base()
                                    },
                                ))
                                .with_children(|list| {
                                    for (index, entry) in explorer.entries.iter().enumerate() {
                                        let selected = explorer.selected == Some(index);
                                        let handle = handle_for(&icons, kind_of(entry));
                                        let size = if entry.category == 1 {
                                            explorer.sizes.get(&index).copied()
                                        } else {
                                            Some(entry.size)
                                        };
                                        let mut row = list.spawn((
                                            Action::Select(index),
                                            Node {
                                                width: percent(100),
                                                min_height: px(58),
                                                padding: UiRect::axes(px(12), px(0)),
                                                flex_direction: FlexDirection::Row,
                                                align_items: AlignItems::Center,
                                                justify_content: JustifyContent::SpaceBetween,
                                                border_radius: BorderRadius::all(px(12)),
                                                ..node_base()
                                            },
                                        ));
                                        if selected {
                                            row.insert(BackgroundColor(Color::srgb(
                                                0.102, 0.102, 0.102,
                                            )));
                                        }
                                        row.with_children(|row| {
                                            cell(row, px(16), |left| {
                                                icon_box(left, handle, 17.0);
                                                left.spawn((
                                                    Text::new(&entry.name),
                                                    TextFont {
                                                        font_size: FontSize::Px(15.0),
                                                        weight: FontWeight(500),
                                                        ..text_font_base()
                                                    },
                                                    TextColor(Color::srgb(0.949, 0.949, 0.949)),
                                                ));
                                            });
                                            row.spawn((
                                                Node {
                                                    flex_shrink: 0.0,
                                                    flex_direction: FlexDirection::Row,
                                                    align_items: AlignItems::Center,
                                                    column_gap: px(12),
                                                    ..node_base()
                                                },
                                            ))
                                            .with_children(|right| {
                                                if selected {
                                                    pill(right, "Open", 0, index);
                                                    pill(right, "Rename", 1, index);
                                                    pill(right, "Copy", 2, index);
                                                    pill(right, "Cut", 3, index);
                                                    pill(right, "Paste", 4, index);
                                                    pill(right, "Delete", 5, index);
                                                }
                                                size_cell(right, size, index);
                                            });
                                        });
                                    }
                                });
                        });
                    if !explorer.message.is_empty() {
                        panel.spawn((
                            Text::new(&explorer.message),
                            TextFont {
                                font_size: FontSize::Px(12.0),
                                ..text_font_base()
                            },
                            TextColor(Color::srgb(0.702, 0.702, 0.702)),
                        ));
                    }
                    if explorer.menu {
                        panel
                            .spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    top: px(72),
                                    right: px(28),
                                    width: px(224),
                                    flex_shrink: 0.0,
                                    padding: UiRect::all(px(8)),
                                    border_radius: BorderRadius::all(px(16)),
                                    flex_direction: FlexDirection::Column,
                                    row_gap: px(2),
                                    border: UiRect::all(px(1)),
                                    ..node_base()
                                },
                                BackgroundColor(Color::srgb(0.055, 0.055, 0.055)),
                                BorderColor::all(Color::srgb(0.149, 0.149, 0.149)),
                            ))
                            .with_children(|menu| {
                                menu_item(menu, 0, "Archive", &icons.archive);
                                menu_item(menu, 1, "Folder", &icons.folder);
                                menu_item(menu, 2, "Text file", &icons.text);
                                menu.spawn((
                                    Node {
                                        height: px(1),
                                        margin: UiRect::axes(px(8), px(6)),
                                        ..node_base()
                                    },
                                    BackgroundColor(Color::srgb(0.122, 0.122, 0.122)),
                                ));
                                menu_item(menu, 3, "Video", &icons.video);
                                menu_item(menu, 4, "Image", &icons.image);
                                menu_item(menu, 5, "Music", &icons.music);
                            });
                    }
                });
        });
}

fn cell(
    parent: &mut ChildSpawnerCommands,
    gap: Val,
    build: impl FnOnce(&mut ChildSpawnerCommands),
) {
    parent
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                overflow: Overflow::clip(),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                row_gap: gap,
                ..node_base()
            },
        ))
        .with_children(build);
}

fn icon(parent: &mut ChildSpawnerCommands, handle: &Handle<Image>, dimension: f32, tint: Color) {
    parent.spawn((
        ImageNode {
            color: tint,
            image: handle.clone(),
            ..image_node_base()
        },
        Node {
            width: px(dimension),
            height: px(dimension),
            flex_shrink: 0.0,
            ..node_base()
        },
    ));
}

fn icon_box(parent: &mut ChildSpawnerCommands, handle: &Handle<Image>, dimension: f32) {
    parent
        .spawn((
            Node {
                width: px(40),
                height: px(40),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(11)),
                ..node_base()
            },
            BackgroundColor(Color::srgb(0.059, 0.059, 0.059)),
            BorderColor::all(Color::srgb(0.133, 0.133, 0.133)),
        ))
        .with_children(|badge| {
            icon(badge, handle, dimension, Color::srgb(0.91, 0.91, 0.91));
        });
}

fn pill(parent: &mut ChildSpawnerCommands, label: &str, kind: u8, index: usize) {
    parent
        .spawn((
            Action::Pill(kind, index),
            Node {
                height: px(26),
                flex_shrink: 0.0,
                padding: UiRect::axes(px(10), px(0)),
                border_radius: BorderRadius::all(px(13)),
                border: UiRect::all(px(1)),
                align_items: AlignItems::Center,
                ..node_base()
            },
            BackgroundColor(Color::srgb(0.102, 0.102, 0.102)),
            BorderColor::all(Color::srgb(0.18, 0.18, 0.18)),
        ))
        .with_children(|pill| {
            pill.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..text_font_base()
                },
                TextColor(Color::srgb(0.91, 0.91, 0.91)),
            ));
        });
}

fn menu_item(parent: &mut ChildSpawnerCommands, kind: u8, label: &str, handle: &Handle<Image>) {
    parent
        .spawn((
            Action::Create(kind),
            Node {
                width: percent(100),
                min_height: px(40),
                flex_shrink: 0.0,
                padding: UiRect::axes(px(10), px(0)),
                border_radius: BorderRadius::all(px(10)),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(12),
                ..node_base()
            },
        ))
        .with_children(|item| {
            icon(item, handle, 16.0, Color::srgb(0.831, 0.831, 0.831));
            item.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..text_font_base()
                },
                TextColor(Color::srgb(0.941, 0.941, 0.941)),
            ));
        });
}

fn size_cell(parent: &mut ChildSpawnerCommands, bytes: Option<u64>, index: usize) {
    let text = match bytes {
        Some(bytes) => format_size(bytes),
        None => "\u{2014}".to_string(),
    };
    let mut marker = parent.spawn((
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(13.0),
            ..text_font_base()
        },
        TextColor(Color::srgb(0.557, 0.557, 0.557)),
    ));
    marker.insert(Weight(index));
}

fn handle_for<'a>(icons: &'a Icons, kind: u8) -> &'a Handle<Image> {
    match kind {
        0 => &icons.archive,
        1 => &icons.folder,
        3 => &icons.image,
        4 => &icons.music,
        5 => &icons.video,
        _ => &icons.text,
    }
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

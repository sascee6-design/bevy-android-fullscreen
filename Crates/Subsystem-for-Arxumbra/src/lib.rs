mod explorer;
mod style;

use bevy::prelude::*;

#[cfg(not(any(target_os = "android", target_os = "ios", target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("Unsupported target operating system");

#[cfg(target_os = "ios")]
#[allow(non_snake_case)]
pub fn Window_initialization() {}

#[cfg(not(target_os = "ios"))]
#[allow(non_snake_case)]
pub fn Window_initialization() {
    #[cfg(target_os = "android")]
    {
        use bevy::android::{android_activity::WindowManagerFlags, ANDROID_APP};
        if let Some(app) = ANDROID_APP.get() {
            app.set_window_flags(WindowManagerFlags::FULLSCREEN, WindowManagerFlags::FORCE_NOT_FULLSCREEN);
        }
    }

    let mut window_plugin = bevy::window::WindowPlugin::default();
    if let Some(window) = &mut window_plugin.primary_window {
        window.mode = bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Current);
        window.decorations = false;
    }

    App::new()
        .add_plugins((
            bevy::app::PanicHandlerPlugin,
            bevy::log::LogPlugin {
                filter: bevy::log::DEFAULT_FILTER.to_string(),
                level: bevy::log::Level::INFO,
                custom_layer: |_| None,
                fmt_layer: |_| None,
            },
            bevy::app::TaskPoolPlugin {
                task_pool_options: bevy::app::TaskPoolOptions {
                    min_total_threads: 1,
                    max_total_threads: usize::MAX,
                    io: bevy::app::TaskPoolThreadAssignmentPolicy {
                        min_threads: 1,
                        max_threads: 4,
                        percent: 0.25,
                        on_thread_spawn: None,
                        on_thread_destroy: None,
                    },
                    async_compute: bevy::app::TaskPoolThreadAssignmentPolicy {
                        min_threads: 1,
                        max_threads: 4,
                        percent: 0.25,
                        on_thread_spawn: None,
                        on_thread_destroy: None,
                    },
                    compute: bevy::app::TaskPoolThreadAssignmentPolicy {
                        min_threads: 1,
                        max_threads: usize::MAX,
                        percent: 1.0,
                        on_thread_spawn: None,
                        on_thread_destroy: None,
                    },
                },
            },
            bevy::diagnostic::FrameCountPlugin,
            bevy::time::TimePlugin,
            bevy::transform::TransformPlugin,
            bevy::diagnostic::DiagnosticsPlugin,
            bevy::input::InputPlugin,
            bevy::input_focus::InputFocusPlugin,
            bevy::input_focus::InputDispatchPlugin,
            window_plugin,
            bevy::a11y::AccessibilityPlugin,
            bevy::asset::AssetPlugin {
                file_path: "assets".to_string(),
                processed_file_path: "imported_assets/Default".to_string(),
                watch_for_changes_override: None,
                use_asset_processor_override: None,
                mode: bevy::asset::AssetMode::Unprocessed,
                meta_check: bevy::asset::AssetMetaCheck::Always,
                unapproved_path_mode: bevy::asset::UnapprovedPathMode::Forbid,
            },
            bevy::winit::WinitPlugin { run_on_any_thread: false },
        ))
        .add_plugins((
            bevy::render::RenderPlugin::default(),
            bevy::image::ImagePlugin {
                default_sampler: bevy::image::ImageSamplerDescriptor::linear(),
            },
            bevy::mesh::MeshPlugin,
            bevy::camera::CameraPlugin,
            bevy::render::pipelined_rendering::PipelinedRenderingPlugin,
            bevy::core_pipeline::CorePipelinePlugin,
            bevy::sprite::SpritePlugin,
            bevy::sprite_render::SpriteRenderPlugin,
            bevy::text::TextPlugin,
            bevy::ui::UiPlugin,
            bevy::ui_render::UiRenderPlugin,
        ))
        .insert_resource(bevy::winit::WinitSettings::desktop_app())
        .insert_resource(ClearColor(Color::srgb(0.0, 0.0, 0.0)))
        .insert_resource(explorer::Explorer::new())
        .add_systems(Startup, (setup, style::bake_icons))
        .add_systems(Update, (explorer::input, explorer::redraw).chain())
        .run();
}

#[allow(non_snake_case)]
pub fn Render_initialization() {}

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((explorer::ScreenRoot, Node {
        width: percent(100), height: percent(100),
        justify_content: JustifyContent::FlexStart,
        align_items: AlignItems::Start,
        padding: UiRect::all(px(16)),
        ..style::node_base()
    })).with_children(|screen| {
        screen.spawn((
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(24)), row_gap: px(24),
                border: UiRect::all(px(2)), border_radius: BorderRadius::all(px(14)),
                ..style::node_base()
            },
            BackgroundColor(Color::srgb(0.095, 0.095, 0.095)),
            BorderColor::all(Color::srgb(0.20, 0.20, 0.20)),
        )).with_children(|card| {
            card.spawn(Node {
                align_items: AlignItems::Center, column_gap: px(20), ..style::node_base()
            }).with_children(|header| {
                header.spawn(Node {
                    width: px(42), height: px(38), position_type: PositionType::Relative,
                    flex_shrink: 0.0, ..style::node_base()
                }).with_children(|icon| {
                    icon.spawn((
                        Node { position_type: PositionType::Absolute, left: px(3), top: px(4),
                            width: px(18), height: px(12), border: UiRect::all(px(2)),
                            border_radius: BorderRadius::all(px(4)), ..style::node_base() },
                        BackgroundColor(Color::srgb(0.095, 0.095, 0.095)),
                        BorderColor::all(Color::srgb(0.89, 0.89, 0.89)),
                    ));
                    icon.spawn((
                        Node { position_type: PositionType::Absolute, left: px(3), top: px(11),
                            width: px(36), height: px(24), border: UiRect::all(px(2)),
                            border_radius: BorderRadius::all(px(4)), ..style::node_base() },
                        BackgroundColor(Color::srgb(0.095, 0.095, 0.095)),
                        BorderColor::all(Color::srgb(0.89, 0.89, 0.89)),
                    ));
                    for (x, width) in [(10, 21), (10, 15)] {
                        let y = if width == 21 { 19 } else { 25 };
                        icon.spawn((
                            Node { position_type: PositionType::Absolute, left: px(x), top: px(y),
                                width: px(width), height: px(2), border_radius: BorderRadius::MAX, ..style::node_base() },
                            BackgroundColor(Color::srgb(0.65, 0.65, 0.65)),
                        ));
                    }
                });
                header.spawn((
                    Text::new("Explorer"),
                    TextFont { font_size: FontSize::Px(32.0), ..style::text_font_base() },
                    TextColor(Color::srgb(0.91, 0.91, 0.91)),
                ));
            });
            card.spawn((
                Node { width: percent(100), height: px(1), ..style::node_base() },
                BackgroundColor(Color::srgb(0.19, 0.19, 0.19)),
            ));
            card.spawn(Node {
                width: percent(100), min_height: px(62),
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(16), row_gap: px(16),
                ..style::node_base()
            }).with_children(|row| {
                row.spawn((
                    Text::new("Files and folders"),
                    TextFont { font_size: FontSize::Px(18.0), ..style::text_font_base() },
                    TextColor(Color::srgb(0.56, 0.56, 0.56)),
                ));
                row.spawn((
                    explorer::Action::Launch,
                    Node {
                        min_width: px(156), height: px(56),
                        align_items: AlignItems::Center, justify_content: JustifyContent::Center,
                        column_gap: px(12), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(10)),
                        ..style::node_base()
                    },
                    BackgroundColor(Color::srgb(0.20, 0.20, 0.20)),
                    BorderColor::all(Color::srgb(0.34, 0.34, 0.34)),
                )).with_children(|button| {
                    button.spawn(Node { position_type: PositionType::Relative, width: px(22), height: px(29), ..style::node_base() })
                        .with_children(|icon| {
                            icon.spawn((
                                Node { position_type: PositionType::Absolute, left: px(4), top: px(1), width: px(14), height: px(24), border_radius: BorderRadius::all(px(7)), ..style::node_base() },
                                BackgroundColor(Color::srgb(0.88, 0.88, 0.88)),
                            ));
                            icon.spawn((
                                Node { position_type: PositionType::Absolute, left: px(0), top: px(18), width: px(22), height: px(5), border_radius: BorderRadius::all(px(2)), ..style::node_base() },
                                BackgroundColor(Color::srgb(0.88, 0.88, 0.88)),
                            ));
                            icon.spawn((
                                Node { position_type: PositionType::Absolute, left: px(8), top: px(8), width: px(6), height: px(6), border_radius: BorderRadius::MAX, ..style::node_base() },
                                BackgroundColor(Color::srgb(0.20, 0.20, 0.20)),
                            ));
                        });
                    button.spawn((
                        Text::new("Launch"),
                        TextFont { font_size: FontSize::Px(22.0), ..style::text_font_base() },
                        TextColor(Color::srgb(0.92, 0.92, 0.92)),
                    ));
                });
            });
        });
    });
}

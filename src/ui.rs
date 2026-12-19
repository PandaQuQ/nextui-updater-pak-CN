use crate::app_state::{AppStateManager, Progress, Submenu};
use crate::config::{save_version_mode, VersionMode};
use crate::update::{do_nextui_release_check, do_update};
use egui::{Button, Color32, FullOutput, ProgressBar};
use egui_backend::egui;
use egui_backend::{sdl2::event::Event, DpiScaling, ShaderVersion};
use egui_sdl2_gl as egui_backend;
use egui_sdl2_gl::egui::{
    CornerRadius, FontData, FontDefinitions, FontFamily, RichText, Spinner, Vec2,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::{io::Read, sync::Arc, time::Instant};

use crate::{Result, SDCARD_ROOT};

const REFERENCE_HEIGHT: f32 = 240.0; // Reference height unit for scaling (240px = 1x scale)
const DEFAULT_DPI_SCALE: f32 = 4.0 / 3.0; // Adjusted for new 240px reference (was 4.0 at 768px = 3x)
const REFERENCE_DPI: f32 = 96.0; // Standard screen DPI reference

// Runtime-calculated scaling based on actual screen DPI
static mut DPI_SCALE_FACTOR: f32 = 1.0;

// Helper function to scale UI values based on display DPI
fn scale(value: f32) -> f32 {
    value //* unsafe { DPI_SCALE_FACTOR }
}

// Helper function to create default text (size is set in style)
fn text(s: impl Into<String>) -> RichText {
    RichText::new(s)
}

// Pre-warm glyph cache for on-device rendering.
// Some GPU/driver/font-atlas combinations only render glyphs that have already been rasterized.
// Also note: glyph atlases are effectively size-dependent, so we prewarm at multiple sizes.
const PREWARM_TEXT_ZH: &str = "\
警告\
NextUI 并不完全支持降级！\
旧版本可能导致部分设置丢失或不稳定\
可能需要手动编辑设置或文件\
已选择版本：\
当前已安装此版本！\
当前已是最新版本：\
发现新版本：\
最新版本：\
暂无版本信息\
返回\
我已了解\
返回到最新版本选项\
确认警告并打开更新选项\
快速更新\
完整更新\
仅更新 MinUI.zip\
解压完整压缩包（基础 + 扩展）\
仍要更新\
退出\
退出 NextUI 更新器\
忽略当前版本\
选择版本\
正在检查更新器更新...\
正在下载更新器...\
正在解压 NextUI 更新器\
解压更新包失败\
自更新成功！正在重启更新器...\
正在检查 NextUI 更新...\
正在获取 NextUI Release 列表...\
获取 Release 失败：\
未获取到任何 Release\
正在获取 NextUI Tag 列表...\
获取 Tag 失败：\
未获取到任何 Tag\
最新 Release 找不到对应的 Tag：\
自更新失败：\
更新失败：\
正在下载更新包...\
未找到可用版本\
未找到可下载的资源文件\
正在下载\
正在解压\
请稍候...\
Roms 文件夹\
已存在，跳过\
更新完成，准备重启...\
正在重启系统...\
GitHub API 请求失败：\
状态：\
响应头：\
下载完成！\
版本模式：稳定版预发布版\
「预发布」\
仅检查稳定版本\
包含预发布（测试）版本\
未获取到任何稳定版 Release\
保存设置失败：\
";

// Prerelease marker shown next to a version
const PRERELEASE_MARK: &str = "「预发布」";

#[allow(clippy::too_many_lines)]
fn nextui_ui(ui: &mut egui::Ui, app_state: &'static AppStateManager) -> egui::Response {
    let current_version = app_state.current_version();
    let mut latest_release = app_state.nextui_release().clone();
    let mut latest_tag = app_state.nextui_tag().clone();
    let mut update_available = true;
    let latest_discarded = app_state.nextui_tag().clone().is_none();

    if app_state.release_selection_menu() {
        let index = app_state.nextui_releases_and_tags_index().unwrap_or(0);
        let relase_and_tag_vector = app_state.nextui_releases_and_tags().unwrap_or_default();
        let release_and_tag = relase_and_tag_vector.get(index).cloned();
        latest_release = release_and_tag.as_ref().map(|r| r.release.clone());
        latest_tag = release_and_tag.map(|r| r.tag.clone());
    }
    let is_prerelease = latest_release.as_ref().is_some_and(|r| r.prerelease);

    if app_state.release_selection_menu() & !app_state.release_selection_confirmed() {
        ui.add_space(scale(4.0));
        ui.label(text(
            "警告\n\
            NextUI 并不完全支持降级！\n\
            旧版本可能导致部分设置丢失或不稳定\n\
            可能需要手动编辑设置或文件",
        ));
    } else {
        // Show release information if available
        match (current_version, latest_tag, latest_release) {
            (Some(current_version), Some(tag), _) => {
                let selected_tag = hint_wrap_nextui_tag(app_state, &tag.name, is_prerelease);
                if tag.commit.sha.starts_with(&current_version) && !latest_discarded {
                    if app_state.release_selection_menu() {
                        // selection view
                        ui.label(text(format!(
                            "已选择版本：{selected_tag}\n当前已安装此版本！"
                        )));
                    } else {
                        ui.label(text(format!("当前已是最新版本：\n{selected_tag}")));
                    }
                    update_available = false;
                } else if app_state.release_selection_menu() {
                    // selection view
                    ui.label(text(format!("已选择版本：{selected_tag}")));
                } else {
                    ui.label(text(format!("发现新版本：{selected_tag}")));
                }
            }
            (_, _, Some(release)) => {
                if app_state.release_selection_menu() {
                    // selection view
                    let selected_tag =
                        hint_wrap_nextui_tag(app_state, &release.tag_name, is_prerelease);
                    ui.label(text(format!("已选择版本：{selected_tag}")));
                } else {
                    ui.label(text(format!(
                        "最新版本：NextUI {}{}",
                        release.tag_name,
                        if is_prerelease { PRERELEASE_MARK } else { "" }
                    )));
                }
            }
            _ => {
                ui.label(text("暂无版本信息"));
            }
        }
    }

    ui.add_space(scale(8.0));

    let response = if app_state.release_selection_menu() & !app_state.release_selection_confirmed()
    {
        let back_button = ui.button(text("返回"));
        if back_button.clicked() {
            app_state.set_release_selection_menu(false);
        }

        let confirm_button = ui.button(text("我已了解"));
        if confirm_button.clicked() {
            app_state.set_release_selection_confirmed(true);
        }

        if back_button.has_focus() {
            app_state.set_hint(Some("返回到最新版本选项".to_string()));
        } else if confirm_button.has_focus() {
            app_state.set_hint(Some("确认警告并打开更新选项".to_string()));
        } else {
            app_state.set_hint(None);
        }

        back_button
    } else if update_available {
        let quick_update_button = ui.add(Button::new(text("快速更新")));

        // Initiate update if button clicked
        if quick_update_button.clicked() {
            // Clear any previous errors
            app_state.set_error(None);
            do_update(app_state, false);
        }

        ui.add_space(scale(4.0));

        let full_update_button = ui.add(Button::new(text("完整更新")));

        if full_update_button.clicked() {
            // Clear any previous errors
            app_state.set_error(None);
            do_update(app_state, true);
        }

        // HINTS
        if quick_update_button.has_focus() {
            app_state.set_hint(Some("仅更新 MinUI.zip".to_string()));
        } else if full_update_button.has_focus() {
            app_state.set_hint(Some("解压完整压缩包（基础 + 扩展）".to_string()));
        } else {
            app_state.set_hint(None);
        }

        quick_update_button
    } else {
        let force_button = ui.button(text("仍要更新"));
        if force_button.clicked() {
            app_state.set_nextui_tag(None); // forget the tag
        }

        let quit_button = ui.button(text("退出"));
        if quit_button.clicked() {
            if app_state.release_selection_menu() {
                app_state.set_release_selection_menu(false);
            } else {
                app_state.set_should_quit(true);
            }
        }

        if quit_button.has_focus() {
            if app_state.release_selection_menu() {
                app_state.set_hint(Some("返回到最新版本选项".to_string()));
            } else {
                app_state.set_hint(Some("退出 NextUI 更新器".to_string()));
            }
        } else if force_button.has_focus() {
            app_state.set_hint(Some("忽略当前版本".to_string()));
        } else {
            app_state.set_hint(None);
        }

        quit_button
    };

    // NextUI-CN: version mode (stable only / include prereleases)
    if app_state.release_selection_menu() {
        return response;
    }
    ui.add_space(scale(6.0));
    let mode = app_state.version_mode();
    let mode_button = ui.add(Button::new(text(format!("版本模式：{}", mode.label()))));
    if mode_button.clicked() {
        let new_mode = mode.toggled();
        app_state.set_version_mode(new_mode);
        app_state.set_error(None);
        if let Err(err) = save_version_mode(new_mode) {
            println!("Saving version mode failed: {err:?}");
            app_state.set_error(Some(format!("保存设置失败：{err}")));
        }
        // re-run the release check with the new filter
        std::thread::spawn(move || do_nextui_release_check(app_state));
    }
    if mode_button.has_focus() {
        app_state.set_hint(Some(
            match mode {
                VersionMode::Stable => "仅检查稳定版本",
                VersionMode::Prerelease => "包含预发布（测试）版本",
            }
            .to_string(),
        ));
    }

    response
}

// Map controller buttons to keyboard keys
fn controller_to_key(button: sdl2::controller::Button) -> Option<sdl2::keyboard::Keycode> {
    match button {
        sdl2::controller::Button::DPadUp => Some(sdl2::keyboard::Keycode::Up),
        sdl2::controller::Button::DPadDown => Some(sdl2::keyboard::Keycode::Down),
        sdl2::controller::Button::DPadLeft => Some(sdl2::keyboard::Keycode::Left),
        sdl2::controller::Button::DPadRight => Some(sdl2::keyboard::Keycode::Right),
        sdl2::controller::Button::B => Some(sdl2::keyboard::Keycode::Return),
        sdl2::controller::Button::A => Some(sdl2::keyboard::Keycode::Escape),
        sdl2::controller::Button::Y => Some(sdl2::keyboard::Keycode::X),
        _ => None,
    }
}

fn setup_ui_style() -> egui::Style {
    let mut style = egui::Style::default();

    // Scale button spacing and padding
    style.spacing.button_padding = Vec2::new(scale(8.0), scale(2.0));
    style.spacing.interact_size = Vec2::new(scale(8.0), scale(8.0));
    style.spacing.item_spacing = Vec2::new(scale(4.0), scale(4.0));

    style.visuals.panel_fill = Color32::BLACK;
    style.visuals.selection.bg_fill = Color32::WHITE;
    style.visuals.selection.stroke.color = Color32::GRAY;

    style.visuals.widgets.inactive.fg_stroke.color = Color32::WHITE;
    style.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;

    style.visuals.widgets.active.bg_fill = Color32::WHITE;
    style.visuals.widgets.active.weak_bg_fill = Color32::WHITE;
    style.visuals.widgets.active.fg_stroke.color = Color32::BLACK;
    style.visuals.widgets.active.corner_radius = CornerRadius::same(255);

    style.visuals.widgets.noninteractive.fg_stroke.color = Color32::WHITE;
    style.visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;

    style.visuals.widgets.hovered.bg_fill = Color32::WHITE;
    style.visuals.widgets.hovered.weak_bg_fill = Color32::TRANSPARENT;
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(255);

    // Set default text size for all TextStyles
    for font_id in style.text_styles.values_mut() {
        font_id.size = scale(10.0);
    }

    style
}

fn init_sdl(
    mock_display_size: Option<(u32, u32)>,
) -> Result<(
    sdl2::Sdl,
    sdl2::video::Window,
    sdl2::EventPump,
    Option<sdl2::controller::GameController>,
)> {
    let sdl_context = sdl2::init()?;
    let video_subsystem = sdl_context.video()?;

    // Get actual screen DPI for scaling
    let dpi = video_subsystem
        .display_dpi(0)
        .unwrap_or((REFERENCE_DPI, REFERENCE_DPI, REFERENCE_DPI))
        .0;

    // Get display bounds for resolution-based scaling fallback
    let (screen_width, screen_height) = if let Some((mock_width, mock_height)) = mock_display_size {
        println!("[DEBUG] Using mock display size: {mock_width}x{mock_height}");
        (mock_width as f32, mock_height as f32)
    } else {
        let display_bounds = video_subsystem.display_bounds(0)?;
        (
            display_bounds.width() as f32,
            display_bounds.height() as f32,
        )
    };

    println!("Screen dimensions: {screen_width}x{screen_height}, reported DPI: {dpi:.0}");

    // Calculate DPI scale factor
    // If DPI detection doesn't work (returns default 96), use resolution-based estimate
    let dpi_scale = if (dpi - REFERENCE_DPI).abs() < 0.1 {
        // DPI detection likely failed, use resolution-based scaling
        // Use 240px as the reference height unit: 480px = 2x, 768px ≈ 3x, 720px = 3x
        let height_scale = (screen_height / REFERENCE_HEIGHT).round();
        println!(
            "DPI detection unreliable, using resolution-based scaling: {height_scale:.1}x ({screen_height}px / {REFERENCE_HEIGHT}px)"
        );
        height_scale.clamp(1.0, 4.0)
    } else {
        // DPI detection worked, use it
        println!(
            "Using DPI-based scaling: {:.2}x (screen height: {:.0}px, DPI: {:.0})",
            dpi / REFERENCE_DPI,
            screen_height,
            dpi
        );
        dpi / REFERENCE_DPI
    };

    println!("Final UI scale factor: {dpi_scale:.2}x");

    unsafe {
        DPI_SCALE_FACTOR = dpi_scale;
    }

    // The window must match the physical screen resolution exactly - the KMSDRM/fbdev
    // backend on device doesn't scale a larger window down to fit, it just shows a
    // cropped corner of it. UI element sizing is handled separately via DpiScaling.
    #[allow(clippy::cast_sign_loss)]
    let (window_width, window_height) = if let Some((mock_width, mock_height)) = mock_display_size {
        (mock_width, mock_height)
    } else {
        (screen_width as u32, screen_height as u32)
    };

    println!("Creating window with size: {window_width}x{window_height}");

    // Initialize game controller subsystem
    let game_controller_subsystem = sdl_context.game_controller()?;
    let available = game_controller_subsystem.num_joysticks()?;

    // Attempt to open the first available game controller
    let controller = (0..available).find_map(|id| {
        if !game_controller_subsystem.is_game_controller(id) {
            return None;
        }

        match game_controller_subsystem.open(id) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("Failed to open controller {id}: {e:?}");
                None
            }
        }
    });

    // Create a window
    let base_title = format!(
        "NextUI 更新器 {}",
        crate::update::installed_updater_version()
    );
    let window_title = if let Some((width, height)) = mock_display_size {
        format!("{base_title} - {width}x{height}, {dpi_scale:.2}x scale")
    } else {
        base_title
    };

    let window = video_subsystem
        .window(&window_title, window_width, window_height)
        .position_centered()
        .opengl()
        .build()?;

    let event_pump = sdl_context.event_pump()?;

    Ok((sdl_context, window, event_pump, controller))
}

fn load_font() -> Result<FontDefinitions> {
    fn read_font(path: &std::path::Path) -> Option<Vec<u8>> {
        if !path.is_file() {
            return None;
        }
        let mut bytes = vec![];
        std::fs::File::open(path)
            .and_then(|mut f| f.read_to_end(&mut bytes))
            .ok()?;
        if crate::font::is_usable_font(&bytes) {
            Some(bytes)
        } else {
            println!("Font is not usable, skipping: {}", path.display());
            None
        }
    }

    let sd_root = PathBuf::from(&*SDCARD_ROOT);

    // Font selected in NextUI settings (built-in or custom:<file> from /Fonts)
    let settings = std::fs::read_to_string(sd_root.join(".userdata/shared/minuisettings.txt"))
        .unwrap_or_default();
    let selected = crate::font::selected_font_file(&settings);
    println!("NextUI font setting: {selected}");

    // Build a fallback list of fonts to maximize glyph coverage on-device.
    // Order matters: earlier fonts take precedence (per glyph), so a custom
    // font without CJK glyphs still gets them from the bundled fonts.
    let mut font_paths: Vec<PathBuf> = vec![];
    match crate::font::resolve_font_path(&sd_root, &selected) {
        Some(path) => font_paths.push(path),
        None => println!("Invalid font setting {selected:?}, using default"),
    }

    // Default NextUI-CN font, then the other bundled CJK-capable fonts
    for name in [crate::font::DEFAULT_FONT_FILE, "font2.ttf", "font3.ttf"] {
        font_paths.push(sd_root.join(".system/res").join(name));
    }

    // Load any other fonts in .system/res as additional fallbacks.
    let mut res_dir = PathBuf::from(&*SDCARD_ROOT);
    res_dir.push(".system/res");
    if let Ok(entries) = std::fs::read_dir(&res_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !(ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")) {
                continue;
            }
            font_paths.push(path);
        }
    }

    // De-dup while preserving order
    let mut deduped: Vec<PathBuf> = vec![];
    for p in font_paths {
        if !deduped.iter().any(|e| e == &p) {
            deduped.push(p);
        }
    }

    let mut font_data: BTreeMap<String, Arc<FontData>> = BTreeMap::new();
    let mut family_order: Vec<String> = vec![];

    for (idx, path) in deduped.iter().enumerate() {
        if let Some(bytes) = read_font(path.as_path()) {
            println!("Loading font: {}", path.display());
            let key = format!("font_{idx}");
            family_order.push(key.clone());
            font_data.insert(key, Arc::new(FontData::from_owned(bytes)));
        }
    }

    if family_order.is_empty() {
        return Err("No usable fonts found in .system/res".into());
    }

    let mut families = BTreeMap::new();
    families.insert(FontFamily::Proportional, family_order.clone());
    families.insert(FontFamily::Monospace, family_order);

    Ok(FontDefinitions {
        font_data,
        families,
    })
}

fn hint_wrap_nextui_tag(
    app_state: &'static AppStateManager,
    tag_name: &str,
    prerelease: bool,
) -> String {
    let mark = if prerelease { PRERELEASE_MARK } else { "" };
    let mut selected_tag = format!("NextUI {tag_name}{mark}");
    if !app_state.release_selection_menu() {
        return selected_tag;
    }
    if !is_most_left_index(app_state) {
        selected_tag = format!("<<     {selected_tag}");
    }
    if !is_most_right_index(app_state) {
        selected_tag = format!("{selected_tag}     >>");
    }
    selected_tag
}

fn is_most_left_index(app_state: &'static AppStateManager) -> bool {
    let index = app_state.nextui_releases_and_tags_index().unwrap_or(0);
    let max_index = app_state
        .nextui_releases_and_tags()
        .unwrap_or_default()
        .len();
    index >= max_index.saturating_sub(1)
}

fn is_most_right_index(app_state: &'static AppStateManager) -> bool {
    app_state.nextui_releases_and_tags_index() == Some(0)
}

fn handle_version_navigation(app_state: &'static AppStateManager, direction: i32) {
    if app_state.release_selection_menu() && app_state.release_selection_confirmed() {
        let index = app_state.nextui_releases_and_tags_index().unwrap_or(0);
        if direction < 0 && !is_most_left_index(app_state) {
            // Navigate left (older versions)
            app_state.set_nextui_releases_and_tags_index(Some(index + 1));
        } else if direction > 0 && !is_most_right_index(app_state) {
            // Navigate right (newer versions)
            app_state.set_nextui_releases_and_tags_index(Some(index - 1));
        }
    }
}

#[allow(clippy::too_many_lines)]
pub fn run_ui(
    app_state: &'static AppStateManager,
    mock_display_size: Option<(u32, u32)>,
) -> Result<()> {
    // Initialize SDL and create window
    let (_sdl_context, window, mut event_pump, _controller) = init_sdl(mock_display_size)?;

    // Create OpenGL context and egui painter
    let _gl_context = window.gl_create_context()?;
    let shader_ver = ShaderVersion::Adaptive;
    let dpi_scale = DEFAULT_DPI_SCALE * unsafe { DPI_SCALE_FACTOR };
    let (mut painter, mut egui_state) =
        egui_backend::with_sdl2(&window, shader_ver, DpiScaling::Custom(dpi_scale));

    // Create egui context and set style
    let egui_ctx = egui::Context::default();
    egui_ctx.set_style(setup_ui_style());

    // Font stuff
    if let Ok(fonts) = load_font() {
        egui_ctx.set_fonts(fonts);
    }

    let start_time: Instant = Instant::now();

    loop {
        if app_state.should_quit() {
            break;
        }

        egui_state.input.time = Some(start_time.elapsed().as_secs_f64());
        egui_ctx.begin_pass(egui_state.input.take());

        // UI rendering
        egui::CentralPanel::default().show(&egui_ctx, |ui| {
            ui.vertical_centered(|ui| {
                // Check application state
                let update_in_progress = app_state.current_operation().is_some();

                let title_prefix = format!(
                    "NextUI 更新器 {}",
                    crate::update::installed_updater_version()
                );
                if app_state.release_selection_menu() {
                    if app_state.release_selection_confirmed() {
                        ui.label(
                            text(title_prefix + " 版本选择")
                                .color(Color32::from_rgb(150, 150, 150)),
                        );
                    } else {
                        ui.label(
                            text(title_prefix + " 版本选择警告")
                                .color(Color32::from_rgb(150, 150, 150)),
                        );
                    }
                } else {
                    ui.label(text(title_prefix).color(Color32::from_rgb(150, 150, 150)));
                }
                ui.add_space(scale(4.0));

                ui.add_enabled_ui(!update_in_progress, |ui| {
                    let submenu = app_state.submenu();
                    let menu = match submenu {
                        Submenu::NextUI => nextui_ui(ui, app_state),
                    };

                    // Focus the first available button for controller navigation
                    ui.memory_mut(|r| {
                        if r.focused().is_none() {
                            r.request_focus(menu.id);
                        }
                    });
                });

                ui.add_space(scale(8.0));

                // Display current operation
                if let Some(operation) = app_state.current_operation() {
                    ui.label(text(operation).color(Color32::from_rgb(150, 150, 150)));
                }

                // Display error if any
                if let Some(error) = app_state.error() {
                    ui.colored_label(Color32::from_rgb(255, 150, 150), text(error));
                }

                // Show progress bar if available
                if let Some(progress) = app_state.progress() {
                    match progress {
                        Progress::Indeterminate => {
                            ui.add_space(scale(4.0));
                            ui.add(Spinner::new().color(Color32::WHITE));
                        }
                        Progress::Determinate(pr) => {
                            let mut progress_bar = ProgressBar::new(pr);
                            // Show percentage only if progress is > 10% to avoid text
                            // escaping the progress bar
                            if pr > 0.1 {
                                progress_bar = progress_bar.show_percentage();
                            }
                            ui.add(progress_bar);
                        }
                    }
                }
            });

            if !app_state.release_selection_menu() && app_state.current_operation().is_none() {
                egui::Area::new(egui::Id::new("version_selector_indicator"))
                    .anchor(egui::Align2::RIGHT_TOP, Vec2::new(scale(-2.0), scale(-2.0)))
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = scale(4.0);

                            // Draw circle background for button
                            let button_size = scale(6.0);
                            let (rect, _response) = ui.allocate_exact_size(
                                Vec2::splat(button_size),
                                egui::Sense::empty(),
                            );
                            ui.painter().circle(
                                rect.center(),
                                button_size / 2.0,
                                Color32::from_rgb(60, 60, 60),
                                egui::Stroke::new(scale(1.0), Color32::from_rgb(100, 100, 100)),
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "X",
                                egui::FontId::proportional(button_size),
                                Color32::from_rgb(180, 180, 180),
                            );

                            ui.label(
                                RichText::new("选择版本")
                                    .size(button_size)
                                    .color(Color32::from_rgb(100, 100, 100)),
                            );
                        });
                    });
            }

            if let Some(hint) = app_state.hint() {
                egui::Area::new(egui::Id::new("hint_area"))
                    .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, scale(-6.0)))
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        // Anchored areas only get the space right of their initial position
                        // (half the screen when centered), so wrap against the full width instead.
                        ui.set_max_width(ui.ctx().screen_rect().width());
                        ui.label(text(hint));
                    });
            }

            // HACK: for some reason dynamic text isn't rendered without this
            ui.allocate_ui(Vec2::ZERO, |ui| {
                ui.label(
                    RichText::new(
                        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789~`!@#$%^&*()-=_+[]{};':\",.<>/?",
                    )
                    .color(Color32::TRANSPARENT),
                );

                // Main body labels/hints use ~10.0
                ui.label(text(PREWARM_TEXT_ZH).color(Color32::TRANSPARENT));

                // Prewarm a larger size as well for safety
                ui.label(
                    RichText::new(PREWARM_TEXT_ZH)
                        .size(scale(18.0))
                        .color(Color32::TRANSPARENT),
                );
                // Small indicator glyphs
                ui.label(
                    RichText::new("X选择版本")
                        .size(scale(6.0))
                        .color(Color32::TRANSPARENT),
                );
            });
        });

        // End frame and render
        let FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            viewport_output,
        } = egui_ctx.end_pass();

        let repaint_after = viewport_output
            .get(&egui::ViewportId::ROOT)
            .expect("Missing ViewportId::ROOT")
            .repaint_delay;

        // Process output
        egui_state.process_output(&window, &platform_output);

        // Paint and swap buffers
        let paint_jobs = egui_ctx.tessellate(shapes, pixels_per_point);
        painter.paint_jobs(None, textures_delta, paint_jobs);
        window.gl_swap_window();

        let handle_back_button = || {
            if app_state.release_selection_menu() {
                app_state.set_release_selection_menu(false);
            } else {
                app_state.set_should_quit(true);
            }
        };

        // Process events
        let mut process_event = |event| {
            match event {
                Event::Quit { .. } => app_state.set_should_quit(true),
                Event::ControllerButtonDown {
                    timestamp, button, ..
                } => {
                    if let Some(keycode) = controller_to_key(button) {
                        let key_event = Event::KeyDown {
                            keycode: Some(keycode),
                            timestamp,
                            window_id: window.id(),
                            scancode: Some(sdl2::keyboard::Scancode::Down),
                            keymod: sdl2::keyboard::Mod::empty(),
                            repeat: false,
                        };
                        egui_state.process_input(&window, key_event, &mut painter);
                    }
                }
                Event::ControllerButtonUp {
                    timestamp, button, ..
                } => {
                    if button == sdl2::controller::Button::A {
                        // Exit with "B" button
                        handle_back_button();
                    }

                    if app_state.release_selection_menu() {
                        // Handle left/right navigation in selection menu
                        if button == sdl2::controller::Button::DPadLeft {
                            handle_version_navigation(app_state, -1);
                        } else if button == sdl2::controller::Button::DPadRight {
                            handle_version_navigation(app_state, 1);
                        }
                    } else {
                        // Add X button to reach selection menu
                        if button == sdl2::controller::Button::Y {
                            app_state.set_release_selection_menu(true);
                        }
                    }

                    if let Some(keycode) = controller_to_key(button) {
                        let key_event = Event::KeyUp {
                            keycode: Some(keycode),
                            timestamp,
                            window_id: window.id(),
                            scancode: Some(sdl2::keyboard::Scancode::Down),
                            keymod: sdl2::keyboard::Mod::empty(),
                            repeat: false,
                        };

                        egui_state.process_input(&window, key_event, &mut painter);
                    }
                }
                // for easy testing on desktop
                Event::KeyDown { keycode, .. } => match keycode {
                    Some(sdl2::keyboard::Keycode::Escape) => handle_back_button(),
                    Some(sdl2::keyboard::Keycode::X) => app_state.set_release_selection_menu(true),
                    Some(sdl2::keyboard::Keycode::Left) => handle_version_navigation(app_state, -1),
                    Some(sdl2::keyboard::Keycode::Right) => handle_version_navigation(app_state, 1),
                    // let egui see the rest (Up/Down focus, Enter to activate)
                    _ => egui_state.process_input(&window, event, &mut painter),
                },
                _ => {
                    // Process other input events
                    egui_state.process_input(&window, event, &mut painter);
                }
            }
        };

        if repaint_after.is_zero() {
            for event in event_pump.poll_iter() {
                process_event(event);
            }
        } else if let Some(event) = event_pump.wait_event_timeout(50) {
            process_event(event);
        }
    }

    Ok(())
}

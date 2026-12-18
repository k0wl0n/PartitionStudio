use eframe::egui::{self, Rect, RichText, Sense, Vec2};

use super::widgets::*;
use super::*;
use crate::model::*;
use crate::ops::{self, CreateSpec};
use crate::real;

/// The short list of what applying to real disks can do, shown above the agreement box.
fn consequences(ui: &mut Ui) {
    egui::Frame::NONE
        .fill(theme::tint(theme::RED, 16))
        .corner_radius(CornerRadius::same(theme::RADIUS_INNER))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("⚠ Before you apply").font(bold(14.0)).color(theme::RED));
            ui.add_space(2.0);
            for line in [
                "These changes are written straight to your disks and can't be undone from this app.",
                "Deleting, formatting or shrinking a partition can erase files for good.",
                "A power cut or an unplugged drive while applying can leave a disk unreadable.",
                "Keep a backup of anything important.",
            ] {
                ui.label(RichText::new(format!("• {line}")).size(12.5).color(LABEL));
            }
        });
}

/// The full terms behind "Read the full terms". The installer shows them too: keep `installer/License.rtf` in step.
fn full_terms(ui: &mut Ui) {
    const TERMS: [&str; 7] = [
        "You choose to make these changes knowingly and at your own risk.",
        "Partition Studio is provided as it is, without any warranty. Its makers are not responsible for lost data, damaged disks, a computer that no longer starts, or any other loss that follows from applying changes.",
        "Check every queued change again before applying: the disk number, the partition, its size, its file system and its drive letter.",
        "Make a backup first and make sure it opens. Data on deleted, formatted, wiped or overwritten partitions usually can't be recovered.",
        "Don't close the program, put the computer to sleep, shut it down or unplug drives while changes are being applied.",
        "Windows itself carries out the changes. If it refuses or stops part-way, a disk can be left between its old and new layout.",
        "System, boot, EFI, reserved and recovery partitions stay protected, and riskier operations stay practice-only, but these safeguards don't replace your own checks.",
    ];
    ui.add_space(4.0);
    egui::Frame::NONE.fill(theme::SURFACE).corner_radius(CornerRadius::same(theme::RADIUS_CONTROL)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt("full_terms").max_height(180.0).show(ui, |ui| {
            ui.label(RichText::new("Terms of use for changing disks").font(bold(13.0)).color(LABEL));
            ui.add_space(4.0);
            for (index, line) in TERMS.iter().enumerate() {
                ui.label(RichText::new(format!("{}. {line}", index + 1)).size(12.0).color(DETAIL_TEXT));
                ui.add_space(2.0);
            }
        });
    });
}

/// Orange notice that Apply in a dry run only simulates the changes.
fn dry_run_warning(ui: &mut Ui, practice_disks: bool) {
    let orange = theme::ORANGE;
    egui::Frame::NONE
        .fill(theme::tint(orange, 16))
        .corner_radius(CornerRadius::same(theme::RADIUS_INNER))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("⚠").font(bold(18.0)).color(orange));
                ui.label(RichText::new("Dry run only — nothing will be written to your disks").font(bold(14.5)).color(LABEL));
            });
            ui.add_space(2.0);
            let how = if practice_disks {
                "Practice disks are on screen, so these changes can only be simulated. To change real disks, open the program on a PC where your disks can be read, then turn on Real Disk Mode (the 🔒 Dry run pill)."
            } else {
                "This is a dry run. To really make these changes, switch to Real Disk Mode (the 🔒 Dry run pill in the header, or the button below)."
            };
            ui.label(RichText::new(how).size(12.5).color(DETAIL_TEXT));
        });
}

const WIPE_METHODS: [(&str, &str); 5] = [
    ("Fill Sectors with Zero", "( Quick )"),
    ("Fill Sectors with One", "( Quick )"),
    ("Fill Sectors with Zero & One", "( Slow )"),
    ("DoD 5220.22-M (3 passes)", "( Very Slow )"),
    ("DoD 5220.28-STD (7 passes)", "( Very Slow )"),
];

impl PartitionApp {
    fn message(&mut self, title: &str, text: &str) {
        self.dialog = Some(Dialog::Message { title: title.into(), text: text.into() });
    }

    pub(super) fn start(&mut self, action: Action) {
        let disk = self.selection.disk;
        if disk >= self.disks.len() {
            return;
        }
        let seg = self.selected_segment();
        let part = self.selected_part().map(|(_, p)| p);
        let error = String::new();

        match action {
            Action::Create => {
                let Some(seg) = seg.filter(|s| s.part.is_none()) else {
                    self.message("Create Partition", "Please select an unallocated space first.");
                    return;
                };
                let d = &self.disks[disk];
                let (allow_primary, allow_logical) = ops::can_create_kind(d);
                if !allow_primary && !allow_logical {
                    self.message("Create Partition", "This disk cannot hold any more partitions.");
                    return;
                }
                let gap_start = align_up(seg.start);
                let gap_size = align_down(seg.start + seg.size - gap_start);
                let letter = free_letters(&self.disks).first().copied();
                self.dialog = Some(Dialog::Create(CreateForm {
                    disk,
                    gap_start,
                    gap_size,
                    allow_primary,
                    allow_logical,
                    kind: if allow_primary { PartKind::Primary } else { PartKind::Logical },
                    label: String::new(),
                    letter,
                    fs: FileSystem::Ntfs,
                    cluster: 0,
                    before: 0.0,
                    size: mb(gap_size),
                    after: 0.0,
                    error,
                }));
            }
            Action::CopyDisk => {
                if self.disks.len() < 2 {
                    self.message("Copy Disk", "Copying a disk needs a second disk to copy to.");
                } else {
                    self.dialog = Some(Dialog::CopyDisk { src: disk, dst: None, fit: true, error });
                }
            }
            Action::WipeDisk => self.dialog = Some(Dialog::Wipe { disk, part: None, method: 0 }),
            Action::DeleteAll | Action::ToGpt | Action::ToMbr | Action::RebuildMbr => {
                let text = match action {
                    Action::DeleteAll => "All partitions on this disk will be deleted. Are you sure?",
                    Action::ToGpt => "Convert this disk to GPT? Partitions and data are kept.",
                    Action::ToMbr => "Convert this disk to MBR? MBR holds at most 4 primary partitions and 2 TB.",
                    _ => "Rebuild the Master Boot Record of this disk?",
                };
                self.dialog = Some(Dialog::Confirm { title: action.label().into(), text: text.into(), then: action, disk });
            }
            Action::AlignAll => self.commit_or_message(|d| ops::align_all(d, disk)),
            Action::InitMbr => self.commit_or_message(|d| ops::initialize(d, disk, PartitionStyle::Mbr)),
            Action::InitGpt => self.commit_or_message(|d| ops::initialize(d, disk, PartitionStyle::Gpt)),
            Action::DiskSurfaceTest => {
                let name = format!("Disk {}", self.disks[disk].number);
                self.open_surface_test(name, self.disks[disk].size);
            }
            Action::DiskProperties => self.dialog = Some(Dialog::Properties { disk, part: None }),
            Action::MigrateOs => self.message(
                action.label(),
                "Use Copy Disk to copy the system disk to another disk. A separate migration wizard is not part of this version.",
            ),
            Action::SpaceAnalyzer => {
                let letter = part.and_then(|p| self.disks[disk].partitions[p].letter);
                self.page = Page::Analyzer;
                if let Some(letter) = letter {
                    let ctx = self.egui_ctx.clone();
                    self.analyzer.scan_drive(&ctx, letter, &self.disks);
                }
            }
            _ => match part {
                Some(part) => self.start_partition_action(action, disk, part),
                None => self.message(action.label(), "Please select a partition first."),
            },
        }
    }

    fn start_partition_action(&mut self, action: Action, disk: usize, part: usize) {
        let d = &self.disks[disk];
        let p = d.partitions[part].clone();
        let error = String::new();
        match action {
            Action::MoveResize => {
                let (before, after) = d.free_around(part);
                self.dialog = Some(Dialog::Resize {
                    disk,
                    part,
                    before: mb(before).floor(),
                    size: mb(p.size).floor(),
                    after: mb(after).floor(),
                    min: mb(p.used + MIB).ceil(),
                    error,
                });
            }
            Action::Extend => {
                let source = (0..d.partitions.len())
                    .filter(|&i| i.abs_diff(part) == 1)
                    .max_by_key(|&i| d.partitions[i].unused());
                self.dialog = Some(Dialog::Extend { disk, part, source, amount: 0.0, error });
            }
            Action::Split => {
                let left = mb(p.size / 2).max(mb(p.used + MIB)).floor();
                self.dialog = Some(Dialog::Split { disk, part, left, error });
            }
            Action::Merge => {
                let other = if part + 1 < d.partitions.len() { Some(part + 1) } else { part.checked_sub(1) };
                self.dialog = Some(Dialog::Merge { disk, part, other, error });
            }
            Action::Copy => self.dialog = Some(Dialog::CopyPart { disk, part, target: None, error }),
            Action::Delete => self.commit_or_message(|ds| ops::delete(ds, disk, part)),
            Action::Format => {
                let fs = if p.fs == FileSystem::Other { FileSystem::Ntfs } else { p.fs };
                self.dialog = Some(Dialog::Format { disk, part, fs, label: p.label.clone(), cluster: 0, error });
            }
            Action::Label => self.dialog = Some(Dialog::Label { disk, part, text: p.label.clone(), error }),
            Action::Letter => {
                let letter = p.letter.or(free_letters(&self.disks).first().copied());
                self.dialog = Some(Dialog::Letter { disk, part, letter, error });
            }
            Action::Cluster => self.dialog = Some(Dialog::Cluster { disk, part, cluster: p.cluster, error }),
            Action::Hide => self.commit_or_message(|ds| ops::set_hidden(ds, disk, part, true)),
            Action::Unhide => self.commit_or_message(|ds| ops::set_hidden(ds, disk, part, false)),
            Action::SetActive => self.commit_or_message(|ds| ops::set_active(ds, disk, part, true)),
            Action::SetInactive => self.commit_or_message(|ds| ops::set_active(ds, disk, part, false)),
            Action::SetPrimary => self.commit_or_message(|ds| ops::set_kind(ds, disk, part, PartKind::Primary)),
            Action::SetLogical => self.commit_or_message(|ds| ops::set_kind(ds, disk, part, PartKind::Logical)),
            Action::Serial => self.dialog = Some(Dialog::Serial { disk, part, text: format!("{:08X}", p.serial), error }),
            Action::TypeId => self.dialog = Some(Dialog::TypeId { disk, part, text: p.type_name.clone(), error }),
            Action::Align => self.commit_or_message(|ds| ops::align(ds, disk, part)),
            Action::FatToNtfs => self.commit_or_message(|ds| ops::convert_fs(ds, disk, part, FileSystem::Ntfs)),
            Action::NtfsToFat => self.commit_or_message(|ds| ops::convert_fs(ds, disk, part, FileSystem::Fat32)),
            Action::CheckFs => {
                self.dialog = Some(Dialog::CheckFs {
                    name: format!("{} ({})", p.display_name(), p.fs.name()),
                    fix: true,
                    progress: 0.0,
                    running: false,
                })
            }
            Action::Explore => {
                let text = match p.letter {
                    Some(letter) if cfg!(windows) => {
                        let _ = std::process::Command::new("explorer.exe").arg(format!("{letter}:\\")).spawn();
                        format!("Opened {letter}:\\ in File Explorer.")
                    }
                    _ => "This partition has no drive letter, so its files cannot be opened here.".to_string(),
                };
                self.message("Explore Partition", &text);
            }
            Action::SurfaceTest => self.open_surface_test(p.display_name(), p.size),
            Action::WipePartition => self.dialog = Some(Dialog::Wipe { disk, part: Some(part), method: 0 }),
            Action::Properties => self.dialog = Some(Dialog::Properties { disk, part: Some(part) }),
            _ => {}
        }
    }

    /// Runs the queued changes on the real disks in a background thread, one after another,
    /// stopping at the first one Windows refuses.
    fn start_real_apply(&mut self, ctx: &egui::Context) {
        let jobs: Vec<(String, Vec<real::RealStep>)> = self
            .pending
            .iter()
            .map(|op| (op.description.clone(), op.real.clone().unwrap_or_default()))
            .collect();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            for (index, (description, steps)) in jobs.into_iter().enumerate() {
                let _ = tx.send(ApplyEvent::Started(index, description));
                repaint.request_repaint();
                for step in &steps {
                    let mut report = |fraction: f32, note: &str| {
                        let _ = tx.send(ApplyEvent::Progress(fraction, note.to_string()));
                        repaint.request_repaint();
                    };
                    if let Err(error) = real::run(step, &mut report) {
                        let _ = tx.send(ApplyEvent::Failed(index, error));
                        repaint.request_repaint();
                        return;
                    }
                }
            }
            let _ = tx.send(ApplyEvent::Finished);
            repaint.request_repaint();
        });
        self.apply_events = Some(rx);
    }

    fn open_surface_test(&mut self, name: String, size: u64) {
        let cells = 600;
        let seed = pseudo_serial(size);
        let bad = if seed % 5 == 0 { vec![(seed as usize) % cells] } else { Vec::new() };
        self.dialog = Some(Dialog::SurfaceTest {
            title: format!("Surface Test - {name} ({})", size_text(size)),
            cells,
            done: 0,
            bad,
            running: false,
        });
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let mut keep = true;
        let free = free_letters(&self.disks);

        match &mut dialog {
            Dialog::Message { title, text } => {
                modal(ctx, title, 420.0, |ui| {
                    ui.label(text.as_str());
                    if right_buttons(ui, &["OK"]) == Some(0) {
                        keep = false;
                    }
                });
            }
            Dialog::Create(form) => {
                let mut result = None;
                modal(ctx, "Create New Partition", 640.0, |ui| {
                    ui.label(RichText::new("Create a new partition in the unallocated space.").color(DETAIL_TEXT));
                    ui.add_space(6.0);
                    let choices = FileSystem::choices_for_size(bytes(form.size));
                    if !choices.contains(&form.fs) {
                        form.fs = FileSystem::Ntfs;
                        form.cluster = 0;
                    }
                    egui::Grid::new("create_grid").num_columns(4).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Partition Label:");
                        let max = form.fs.label_max().unwrap_or(255);
                        ui.add(egui::TextEdit::singleline(&mut form.label).char_limit(max).desired_width(160.0));
                        ui.label("Create As:");
                        let kind_text = if form.kind == PartKind::Primary { "Primary" } else { "Logical" };
                        ui.add_enabled_ui(form.allow_primary && form.allow_logical, |ui| {
                            egui::ComboBox::from_id_salt("create_as").selected_text(kind_text).show_ui(ui, |ui| {
                                if form.allow_primary {
                                    ui.selectable_value(&mut form.kind, PartKind::Primary, "Primary");
                                }
                                if form.allow_logical {
                                    ui.selectable_value(&mut form.kind, PartKind::Logical, "Logical");
                                }
                            });
                        });
                        ui.end_row();

                        ui.label("Drive Letter:");
                        letter_combo(ui, "create_letter", &mut form.letter, &free, form.fs.has_letter());
                        ui.label("File System:");
                        egui::ComboBox::from_id_salt("create_fs").selected_text(form.fs.name()).show_ui(ui, |ui| {
                            for fs in &choices {
                                if ui.selectable_value(&mut form.fs, *fs, fs.name()).changed() {
                                    form.cluster = 0;
                                }
                            }
                        });
                        ui.end_row();

                        ui.label("Cluster Size:");
                        cluster_combo(ui, "create_cluster", &mut form.cluster, form.fs, bytes(form.size));
                        ui.end_row();
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new("Size And Location").strong());
                    let total = mb(form.gap_size).floor();
                    location_bar(ui, total, form.before, form.size, COLOR_PRIMARY);
                    size_fields(ui, &mut form.before, &mut form.size, &mut form.after, total, 1.0);
                    show_error(ui, &form.error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => {
                            let spec = CreateSpec {
                                start: form.gap_start + bytes(form.before),
                                size: bytes(form.size),
                                fs: form.fs,
                                label: form.label.clone(),
                                letter: form.letter,
                                kind: form.kind,
                                cluster: form.cluster,
                            };
                            let disk = form.disk;
                            result = Some(self.commit(|d| ops::create(d, disk, spec)));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, &mut form.error, result);
            }
            Dialog::Format { disk, part, fs, label, cluster, error } => {
                let (disk, part) = (*disk, *part);
                let size = self.disks[disk].partitions[part].size;
                let mut result = None;
                modal(ctx, "Format Partition", 460.0, |ui| {
                    let choices = FileSystem::choices_for_size(size);
                    egui::Grid::new("fmt").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Partition Label:");
                        ui.add(egui::TextEdit::singleline(label).char_limit(fs.label_max().unwrap_or(255)).desired_width(220.0));
                        ui.end_row();
                        ui.label("File System:");
                        egui::ComboBox::from_id_salt("fmt_fs").selected_text(fs.name()).show_ui(ui, |ui| {
                            for choice in &choices {
                                if ui.selectable_value(fs, *choice, choice.name()).changed() {
                                    *cluster = 0;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Cluster Size:");
                        cluster_combo(ui, "fmt_cluster", cluster, *fs, size);
                        ui.end_row();
                    });
                    ui.add_space(6.0);
                    ui.label(RichText::new("Formatting erases everything on this partition.").color(DETAIL_TEXT));
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => {
                            let (fs, label, cluster) = (*fs, label.clone(), *cluster);
                            result = Some(self.commit(|d| ops::format(d, disk, part, fs, label, cluster)));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Resize { disk, part, before, size, after, min, error } => {
                let (disk, part) = (*disk, *part);
                let total = *before + *size + *after;
                let space_start = {
                    let d = &self.disks[disk];
                    if part == 0 { d.first_usable() } else { d.partitions[part - 1].end() }
                };
                let mut result = None;
                modal(ctx, "Move/Resize Partition", 600.0, |ui| {
                    ui.label(RichText::new("Type sizes or drag the slider to move and resize the partition.").color(DETAIL_TEXT));
                    ui.add_space(6.0);
                    location_bar(ui, total, *before, *size, COLOR_PRIMARY);
                    size_fields(ui, before, size, after, total, *min);
                    ui.label(RichText::new(format!("Smallest allowed size: {} (space in use)", size_text(bytes(*min)))).size(12.0).color(DETAIL_TEXT));
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => {
                            let (start, new_size) = (space_start + bytes(*before), bytes(*size));
                            result = Some(self.commit(|d| ops::move_resize(d, disk, part, start, new_size)));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Extend { disk, part, source, amount, error } => {
                let (disk, part) = (*disk, *part);
                let d = &self.disks[disk];
                let names: Vec<(usize, String, u64)> = (0..d.partitions.len())
                    .filter(|&i| i.abs_diff(part) == 1)
                    .map(|i| {
                        let p = &d.partitions[i];
                        (i, format!("{} ({}, {} free)", p.display_name(), p.fs.name(), size_text(p.unused())), p.unused().saturating_sub(MIB))
                    })
                    .collect();
                let target = d.partitions[part].display_name();
                let mut result = None;
                modal(ctx, "Extend Partition", 560.0, |ui| {
                    ui.label(format!("Extend {target} by taking free space from a neighbouring partition."));
                    ui.add_space(6.0);
                    if names.is_empty() {
                        ui.label(RichText::new("There is no neighbouring partition to take space from.").color(DETAIL_TEXT));
                    } else {
                        ui.horizontal(|ui| {
                            ui.label("Take Free Space from:");
                            let current = names.iter().find(|n| Some(n.0) == *source).map(|n| n.1.clone()).unwrap_or_default();
                            egui::ComboBox::from_id_salt("ext_src").selected_text(current).width(300.0).show_ui(ui, |ui| {
                                for (i, name, _) in &names {
                                    ui.selectable_value(source, Some(*i), name);
                                }
                            });
                        });
                        let max = names.iter().find(|n| Some(n.0) == *source).map(|n| mb(n.2).floor()).unwrap_or(0.0);
                        *amount = amount.min(max);
                        ui.horizontal(|ui| {
                            ui.label("How much space do you want to take?");
                            ui.add(egui::Slider::new(amount, 0.0..=max.max(0.0)).suffix(" MB").step_by(1.0));
                        });
                    }
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => match *source {
                            Some(src) => {
                                let amount = bytes(*amount);
                                result = Some(self.commit(|d| ops::extend(d, disk, part, src, amount)));
                            }
                            None => keep = false,
                        },
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Split { disk, part, left, error } => {
                let (disk, part) = (*disk, *part);
                let p = self.disks[disk].partitions[part].clone();
                let new_letter = free.first().copied();
                let mut result = None;
                modal(ctx, "Split Partition", 560.0, |ui| {
                    ui.label(format!("Split {} into two partitions.", p.display_name()));
                    ui.add_space(6.0);
                    let total = mb(p.size).floor();
                    let min = mb(p.used + MIB).ceil();
                    let max = (total - 1.0).max(min);
                    location_bar(ui, total, 0.0, *left, COLOR_PRIMARY);
                    ui.horizontal(|ui| {
                        ui.label("Original Partition Size:");
                        ui.add(egui::DragValue::new(left).range(min..=max).suffix(" MB").speed(16.0).max_decimals(0));
                        ui.label(format!("New Partition Size: {}", size_text(bytes(total - *left))));
                    });
                    ui.add(egui::Slider::new(left, min..=max).show_value(false));
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => {
                            let left = bytes(*left);
                            result = Some(self.commit(|d| ops::split(d, disk, part, left, new_letter)));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Merge { disk, part, other, error } => {
                let (disk, part) = (*disk, *part);
                let d = &self.disks[disk];
                let options: Vec<(usize, String)> = (0..d.partitions.len())
                    .filter(|&i| i.abs_diff(part) == 1)
                    .map(|i| (i, format!("{} ({})", d.partitions[i].display_name(), size_text(d.partitions[i].size))))
                    .collect();
                let name = d.partitions[part].display_name();
                let mut result = None;
                modal(ctx, "Merge Partition", 520.0, |ui| {
                    ui.label(format!("Merge a neighbouring partition into {name}. Its files are kept in a folder on {name}."));
                    ui.add_space(6.0);
                    if options.is_empty() {
                        ui.label(RichText::new("There is no neighbouring partition to merge.").color(DETAIL_TEXT));
                    }
                    for (i, label) in &options {
                        ui.radio_value(other, Some(*i), label);
                    }
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => match *other {
                            Some(o) => result = Some(self.commit(|d| ops::merge(d, disk, part, o))),
                            None => keep = false,
                        },
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::CopyPart { disk, part, target, error } => {
                let (disk, part) = (*disk, *part);
                let source = self.disks[disk].partitions[part].clone();
                let gaps: Vec<(usize, u64, u64, String)> = self
                    .disks
                    .iter()
                    .enumerate()
                    .flat_map(|(di, d)| {
                        d.segments()
                            .into_iter()
                            .filter(|s| s.part.is_none() && s.size > source.used + 2 * MIB)
                            .map(move |s| (di, s.start, s.size, format!("Disk {}: Unallocated {}", d.number, size_text(s.size))))
                    })
                    .collect();
                let mut result = None;
                modal(ctx, "Copy Partition", 520.0, |ui| {
                    ui.label(format!("Copy {} ({} used) to unallocated space:", source.display_name(), size_text(source.used)));
                    ui.add_space(6.0);
                    if gaps.is_empty() {
                        ui.label(RichText::new("No unallocated space is large enough. Shrink or delete a partition first.").color(DETAIL_TEXT));
                    }
                    for (di, start, size, label) in &gaps {
                        ui.radio_value(target, Some((*di, *start, *size)), label);
                    }
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => match *target {
                            Some((di, start, size)) => {
                                let fitted = align_down(size.saturating_sub(align_up(start) - start)).min(source.size.max(source.used + MIB));
                                result = Some(self.commit(|d| ops::copy(d, (disk, part), di, start, fitted)));
                            }
                            None => *error = "Choose where to copy the partition.".into(),
                        },
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Label { disk, part, text, error } => {
                let (disk, part) = (*disk, *part);
                let fs = self.disks[disk].partitions[part].fs;
                let mut result = None;
                modal(ctx, "Change Partition Label", 460.0, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Partition Label:");
                        ui.add(egui::TextEdit::singleline(text).char_limit(fs.label_max().unwrap_or(255)).desired_width(260.0));
                    });
                    if let Some(max) = fs.label_max() {
                        ui.label(RichText::new(format!("{} labels can have up to {max} characters.", fs.name())).size(12.0).color(DETAIL_TEXT));
                    }
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => {
                            let label = text.clone();
                            result = Some(self.commit(|d| ops::set_label(d, disk, part, label)));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Letter { disk, part, letter, error } => {
                let (disk, part) = (*disk, *part);
                let current = self.disks[disk].partitions[part].letter;
                let mut options = free.clone();
                if let Some(c) = current {
                    options.push(c);
                    options.sort();
                }
                let mut result = None;
                modal(ctx, "Change Drive Letter", 420.0, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("New Drive Letter:");
                        letter_combo(ui, "letter", letter, &options, true);
                    });
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) if *letter == current => keep = false,
                        Some(0) => {
                            let chosen = *letter;
                            result = Some(self.commit(|d| {
                                d[disk].partitions[part].letter = None;
                                ops::set_letter(d, disk, part, chosen)
                            }));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Cluster { disk, part, cluster, error } => {
                let (disk, part) = (*disk, *part);
                let fs = self.disks[disk].partitions[part].fs;
                let size = self.disks[disk].partitions[part].size;
                let mut result = None;
                modal(ctx, "Change Cluster Size", 420.0, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("New Cluster Size:");
                        cluster_combo(ui, "cl", cluster, fs, size);
                    });
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => {
                            let c = *cluster;
                            result = Some(self.commit(|d| ops::set_cluster(d, disk, part, c)));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Serial { disk, part, text, error } => {
                let (disk, part) = (*disk, *part);
                let mut result = None;
                modal(ctx, "Change Partition Serial Number", 440.0, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("New Serial Number:");
                        ui.add(egui::TextEdit::singleline(text).char_limit(8).desired_width(120.0));
                        if ui.button("Random").clicked() {
                            *text = format!("{:08X}", pseudo_serial(ui.input(|i| i.time.to_bits())));
                        }
                    });
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => match u32::from_str_radix(text.trim(), 16) {
                            Ok(serial) => result = Some(self.commit(|d| ops::set_serial(d, disk, part, serial))),
                            Err(_) => *error = "Enter up to 8 hexadecimal digits (0-9, A-F).".into(),
                        },
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::TypeId { disk, part, text, error } => {
                let (disk, part) = (*disk, *part);
                let choices: &[&str] = if self.disks[disk].style == PartitionStyle::Gpt {
                    &["Data Partition", "EFI System partition", "Reserved Partition", "Recovery Partition", "Linux filesystem", "Linux swap"]
                } else {
                    &["Primary", "0x07 NTFS/exFAT", "0x0B FAT32", "0x0C FAT32 LBA", "0x83 Linux", "0x82 Linux swap", "0x27 Hidden recovery", "0xEF EFI System partition"]
                };
                let mut result = None;
                modal(ctx, "Change Partition Type ID", 480.0, |ui| {
                    ui.label(RichText::new("Changing partition ID might prevent some operating systems from working with the partition.").color(DETAIL_TEXT));
                    ui.horizontal(|ui| {
                        ui.label("New Type ID:");
                        egui::ComboBox::from_id_salt("tid").selected_text(text.as_str()).width(260.0).show_ui(ui, |ui| {
                            for c in choices {
                                ui.selectable_value(text, c.to_string(), *c);
                            }
                        });
                    });
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => {
                            let t = text.clone();
                            result = Some(self.commit(|d| ops::set_type_id(d, disk, part, t)));
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::Wipe { disk, part, method } => {
                let (disk, part) = (*disk, *part);
                let target = match part {
                    Some(p) => self.disks[disk].partitions[p].display_name(),
                    None => format!("Disk {}", self.disks[disk].number),
                };
                let mut chosen = false;
                modal(ctx, "Wiping Disk or Partition", 480.0, |ui| {
                    ui.label(format!("This will remove every sector of data on {target}. Wiped data cannot be recovered."));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Wiping Method:").strong());
                    for (index, (name, speed)) in WIPE_METHODS.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.radio_value(method, index, *name);
                            ui.label(RichText::new(*speed).color(DETAIL_TEXT));
                        });
                    }
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => chosen = true,
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                if chosen {
                    keep = false;
                    let name = WIPE_METHODS[*method].0;
                    match part {
                        Some(p) => self.commit_or_message(|d| ops::wipe_partition(d, disk, p, name)),
                        None => self.commit_or_message(|d| ops::wipe_disk(d, disk, name)),
                    }
                }
            }
            Dialog::Properties { disk, part } => {
                let d = &self.disks[*disk];
                let rows: Vec<(&str, String)> = match part.map(|p| &d.partitions[p]) {
                    Some(p) => vec![
                        ("Partition", p.display_name()),
                        ("File System", p.fs.name().into()),
                        ("Partition Label", if p.label.is_empty() { "-".into() } else { p.label.clone() }),
                        ("Drive Letter", p.letter.map(|l| format!("{l}:")).unwrap_or_else(|| "None".into())),
                        ("Capacity", size_text(p.size)),
                        ("Used Space", size_text(p.used)),
                        ("Free Space", size_text(p.unused())),
                        ("Cluster Size", cluster_text(p.cluster)),
                        ("Partition Starting LBA", format!("{}", p.start / SECTOR)),
                        ("Total Sectors", format!("{}", p.size / SECTOR)),
                        ("Partition Offset", format!("{} bytes", p.start)),
                        ("Aligned (1 MB)", if p.start % ALIGNMENT == 0 { "Yes".into() } else { "No".into() }),
                        ("Type", type_text(d, Some(p))),
                        ("Status", p.status()),
                        ("Serial Number", format!("{:04X}-{:04X}", p.serial >> 16, p.serial & 0xFFFF)),
                    ],
                    None => vec![
                        ("Disk", format!("Disk {}", d.number)),
                        ("Model", d.model.clone()),
                        ("Capacity", size_text(d.size)),
                        ("Partition Style", d.style.name().into()),
                        ("Removable", if d.removable { "Yes".into() } else { "No".into() }),
                        ("Total Sectors", format!("{}", d.size / SECTOR)),
                        ("Bytes per Sector", "512".into()),
                        ("Partitions", format!("{}", d.partitions.len())),
                        ("Used Space", size_text(d.used_total())),
                    ],
                };
                let title = if part.is_some() { "Partition Properties" } else { "Disk Properties" };
                modal(ctx, title, 440.0, |ui| {
                    egui::Grid::new("props").num_columns(2).striped(true).spacing([20.0, 6.0]).show(ui, |ui| {
                        for (k, v) in &rows {
                            ui.label(RichText::new(*k).color(DETAIL_TEXT));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                    if right_buttons(ui, &["OK"]) == Some(0) {
                        keep = false;
                    }
                });
            }
            Dialog::Confirm { title, text, then, disk } => {
                let mut yes = false;
                modal(ctx, title, 440.0, |ui| {
                    ui.label(text.as_str());
                    match right_buttons(ui, &["Yes", "No"]) {
                        Some(0) => yes = true,
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                if yes {
                    keep = false;
                    let disk = *disk;
                    match then {
                        Action::DeleteAll => self.commit_or_message(|d| ops::delete_all(d, disk)),
                        Action::ToGpt => self.commit_or_message(|d| ops::convert_style(d, disk, PartitionStyle::Gpt)),
                        Action::ToMbr => self.commit_or_message(|d| ops::convert_style(d, disk, PartitionStyle::Mbr)),
                        Action::RebuildMbr => {
                            let number = self.disks[disk].number;
                            self.commit_or_message(move |_| Ok(format!("Rebuild MBR: Disk {number}")));
                        }
                        _ => {}
                    }
                }
            }
            Dialog::SurfaceTest { title, cells, done, bad, running } => {
                if *running && *done < *cells {
                    *done = (*done + 3).min(*cells);
                    ctx.request_repaint();
                }
                modal(ctx, title, 560.0, |ui| {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!*running || *done >= *cells, egui::Button::new("Start Now")).clicked() {
                            *running = true;
                            *done = 0;
                        }
                        ui.label(format!("Scanned: {}%", *done * 100 / *cells));
                    });
                    let cols = 44;
                    let cell = 11.6;
                    let rows = cells.div_ceil(cols);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(cols as f32 * cell, rows as f32 * cell), Sense::hover());
                    for i in 0..*cells {
                        let r = Rect::from_min_size(rect.min + Vec2::new((i % cols) as f32 * cell, (i / cols) as f32 * cell), Vec2::splat(cell - 2.0));
                        let color = if i >= *done {
                            theme::TRACK
                        } else if bad.contains(&i) {
                            theme::RED
                        } else {
                            theme::GREEN
                        };
                        ui.painter().rect_filled(r, 1.0, color);
                    }
                    ui.horizontal(|ui| {
                        legend_square(ui, theme::GREEN, "Disk block without read error");
                        legend_square(ui, theme::RED, "Reading error");
                    });
                    if *done >= *cells && *running {
                        ui.label(if bad.is_empty() { "No bad sectors were found." } else { "Some blocks could not be read." });
                    }
                    ui.label(RichText::new("Simulated scan: this version does not read the device.").size(11.0).color(DETAIL_TEXT));
                    if right_buttons(ui, &["Close"]) == Some(0) {
                        keep = false;
                    }
                });
            }
            Dialog::CheckFs { name, fix, progress, running } => {
                if *running && *progress < 1.0 {
                    *progress = (*progress + 0.01).min(1.0);
                    ctx.request_repaint();
                }
                modal(ctx, "Check File System", 460.0, |ui| {
                    ui.label(format!("Partition: {name}"));
                    ui.radio_value(fix, false, "Check only. (Do not fix detected errors.)");
                    ui.radio_value(fix, true, "Check & fix detected errors.");
                    ui.add(egui::ProgressBar::new(*progress).show_percentage());
                    if *progress >= 1.0 {
                        ui.label("The file system was checked and no problems were found (simulated).");
                    }
                    match right_buttons(ui, &["Start", "Close"]) {
                        Some(0) => {
                            *running = true;
                            *progress = 0.0;
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
            }
            Dialog::CopyDisk { src, dst, fit, error } => {
                let src = *src;
                let others: Vec<(usize, String)> = self
                    .disks
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != src)
                    .map(|(i, d)| (i, format!("Disk {} ({}, {})", d.number, d.model, size_text(d.size))))
                    .collect();
                let source_number = self.disks[src].number;
                let mut result = None;
                modal(ctx, "Copy Disk Wizard", 520.0, |ui| {
                    ui.label(format!("Copy Disk {source_number} to another disk. All data on the target disk will be destroyed."));
                    ui.add_space(6.0);
                    for (i, label) in &others {
                        ui.radio_value(dst, Some(*i), label);
                    }
                    ui.add_space(4.0);
                    ui.radio_value(fit, true, "Fit partitions to entire disk");
                    ui.radio_value(fit, false, "Copy partitions without resizing");
                    show_error(ui, error);
                    match right_buttons(ui, &["OK", "Cancel"]) {
                        Some(0) => match *dst {
                            Some(dst) => {
                                let f = *fit;
                                result = Some(self.commit(|d| ops::copy_disk(d, src, dst, f)));
                            }
                            None => *error = "Choose a target disk.".into(),
                        },
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                settle(&mut keep, error, result);
            }
            Dialog::ApplyConfirm { agreed, show_terms } => {
                let mut start = false;
                let mut go_real = false;
                let real_mode = self.real_mode;
                let blocked: Vec<String> = self
                    .pending
                    .iter()
                    .filter_map(|op| op.real.as_ref().err().map(|why| format!("{}: {why}", op.description)))
                    .collect();
                let title = if real_mode { "Apply to Real Disks" } else { "Apply Changes (Dry Run)" };
                let practice_disks = !self.real_disks_loaded;
                modal(ctx, title, 560.0, |ui| {
                    if !real_mode {
                        dry_run_warning(ui, practice_disks);
                        ui.add_space(8.0);
                    }
                    ui.label(RichText::new(if real_mode { "Apply pending changes?" } else { "Changes to simulate:" }).strong());
                    for (i, op) in self.pending.iter().enumerate() {
                        ui.label(format!("{}. {}", i + 1, op.description));
                    }
                    ui.add_space(4.0);
                    if !real_mode {
                        ui.label(RichText::new("A dry run only updates the on-screen layout, which becomes the new starting point. Reload (F5) shows your disks as they really are.").size(12.0).color(DETAIL_TEXT));
                        let labels: &[&str] = if practice_disks { &["Run Dry Run", "Cancel"] } else { &["Run Dry Run", "Real Disk Mode…", "Cancel"] };
                        match right_buttons(ui, labels) {
                            Some(0) => start = true,
                            Some(1) if !practice_disks => go_real = true,
                            Some(_) => keep = false,
                            None => {}
                        }
                    } else if !blocked.is_empty() {
                        ui.label(RichText::new("These changes can't run on real disks. Undo them first, or turn Real Disk Mode off:").color(theme::RED));
                        for line in &blocked {
                            ui.label(RichText::new(format!("• {line}")).size(12.0).color(DETAIL_TEXT));
                        }
                        if right_buttons(ui, &["OK"]).is_some() {
                            keep = false;
                        }
                    } else {
                        consequences(ui);
                        ui.add_space(10.0);
                        ui.scope(|ui| {
                            // A square box, so it doesn't read as a round radio button.
                            let widgets = &mut ui.visuals_mut().widgets;
                            for w in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
                                w.corner_radius = CornerRadius::same(4);
                            }
                            ui.checkbox(agreed, RichText::new("I understand the consequences and have checked every change above.").strong());
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(26.0);
                            if ui.link(if *show_terms { "Hide the full terms" } else { "Read the full terms" }).clicked() {
                                *show_terms = !*show_terms;
                            }
                        });
                        if *show_terms {
                            full_terms(ui);
                        }
                        match right_buttons_gated(ui, &["Apply to Disks", "Cancel"], *agreed) {
                            Some(0) => start = true,
                            Some(_) => keep = false,
                            None => {}
                        }
                    }
                });
                if go_real {
                    // Queued changes stay. With administrator rights the dialog simply turns into the
                    // real-disk version; without them, restarting is offered.
                    if self.admin {
                        self.real_mode = true;
                        self.source_note = self.mode_note();
                    } else {
                        dialog = Dialog::UnlockReal { error: String::new() };
                    }
                } else if start && real_mode {
                    self.start_real_apply(ctx);
                    dialog = Dialog::ApplyingReal { current: 0, total: self.pending.len(), text: String::new(), step: None, failed: None, finished: false };
                } else if start {
                    dialog = Dialog::Applying { done: 0, total: self.pending.len(), progress: 0.0 };
                }
            }
            Dialog::ApplyingReal { current, total, text, step, failed, finished } => {
                if let Some(rx) = &self.apply_events {
                    while let Ok(event) = rx.try_recv() {
                        match event {
                            ApplyEvent::Started(index, description) => {
                                *current = index;
                                *text = description;
                                *step = None;
                            }
                            ApplyEvent::Progress(fraction, note) => *step = Some((fraction, note)),
                            ApplyEvent::Failed(index, error) => {
                                *current = index;
                                *failed = Some(error);
                                *finished = true;
                            }
                            ApplyEvent::Finished => {
                                *current = *total;
                                *finished = true;
                            }
                        }
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                if *finished {
                    self.apply_events = None;
                    let (done, total) = (*current, *total);
                    let message = match failed.take() {
                        None => format!("Successful. {total} operation(s) were applied to your disks."),
                        Some(error) => format!(
                            "Stopped at operation {} of {total}: {text}\n\nWindows said: {error}\n\n{done} operation(s) finished before it. The disk layout is being read again so the screen matches your disks.",
                            done + 1
                        ),
                    };
                    self.pending.clear();
                    self.loading = Some(super::spawn_reader(ctx));
                    self.source_note = "Reading your disks…".into();
                    dialog = Dialog::Message { title: "Apply Pending Operation(s)...".into(), text: message };
                } else {
                    let (now, all, label, within) = (*current, *total, text.clone(), step.clone());
                    modal(ctx, "Applying to Real Disks…", 480.0, |ui| {
                        ui.label(RichText::new(format!("{} of {} pending operations.", now + 1, all)).strong());
                        ui.label(label);
                        let fraction = within.as_ref().map(|(f, _)| *f).unwrap_or(0.0);
                        ui.add(egui::ProgressBar::new((now as f32 + fraction) / all.max(1) as f32).animate(true));
                        if let Some((_, note)) = within {
                            ui.label(RichText::new(note).size(12.0).color(DETAIL_TEXT));
                        }
                        ui.label(RichText::new("Please don't close the program or turn off the computer.").size(12.0).color(DETAIL_TEXT));
                    });
                }
            }
            Dialog::UnlockReal { error } => {
                let mut restart = false;
                modal(ctx, "Real Disk Mode", 520.0, |ui| {
                    ui.label("In Real Disk Mode, Apply writes your queued changes to your actual disks, after you agree to the consequences.");
                    ui.add_space(6.0);
                    ui.label(RichText::new("Safety locks that stay on:").strong());
                    for line in [
                        "System, boot, EFI, reserved and recovery partitions are never touched.",
                        "Only create, remove, format, resize (without moving), split, label, drive letter, hide and active run for real.",
                        "Merge, extend, move, copy, wipe and conversions of non-empty disks stay practice-only.",
                        "Nothing runs until you press Apply and tick that you understand the consequences.",
                    ] {
                        ui.label(RichText::new(format!("• {line}")).size(12.5).color(DETAIL_TEXT));
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("Changing disks needs administrator rights. The program will restart and Windows will ask for permission. Pending changes are lost. To skip this next time, keep Settings › Start as administrator on.").color(theme::ORANGE));
                    show_error(ui, error);
                    match right_buttons(ui, &["Restart as Administrator", "Cancel"]) {
                        Some(0) => restart = true,
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                if restart {
                    match real::restart_as_admin() {
                        Ok(()) => {
                            crate::tray::shutdown();
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            keep = false;
                        }
                        Err(e) => *error = format!("Could not restart: {e}"),
                    }
                }
            }
            Dialog::Applying { done, total, progress } => {
                *progress += 0.03;
                if *progress >= 1.0 {
                    *progress = 0.0;
                    *done += 1;
                }
                ctx.request_repaint();
                if *done >= *total {
                    self.pending.clear();
                    let total = *total;
                    dialog = Dialog::Message {
                        title: "Dry Run Finished".into(),
                        text: format!(
                            "{total} operation(s) were simulated on the on-screen layout only. Your real disks were not changed.\n\nTo make real changes, turn on Real Disk Mode (the 🔒 Dry run pill) and apply again."
                        ),
                    };
                } else {
                    let description = self.pending[*done].description.clone();
                    let (done_now, total_now, prog) = (*done, *total, *progress);
                    modal(ctx, "Dry Run: Simulating Operation(s)...", 480.0, |ui| {
                        ui.label(RichText::new(format!("{} of {} pending operations.", done_now + 1, total_now)).strong());
                        ui.label(description);
                        ui.add(egui::ProgressBar::new((done_now as f32 + prog) / total_now as f32).show_percentage());
                    });
                }
            }
            Dialog::ReloadConfirm => {
                let mut reload = false;
                modal(ctx, "Reload Disk", 460.0, |ui| {
                    ui.label(RichText::new("Do you want to continue this operation?").strong());
                    ui.label("Some operations are pending. If you continue, the pending operations will be canceled.");
                    match right_buttons(ui, &["Yes", "No"]) {
                        Some(0) => reload = true,
                        Some(_) => keep = false,
                        None => {}
                    }
                });
                if reload {
                    keep = false;
                    self.reload(ctx);
                }
            }
            Dialog::QuitConfirm => {
                modal(ctx, "Quit the program?", 460.0, |ui| {
                    ui.label(RichText::new("Quit the program?").strong());
                    ui.label("You are about to quit the program and cancel all pending operations. The changes you have made will be lost.");
                    match right_buttons(ui, &["Yes", "No"]) {
                        Some(0) => {
                            keep = false;
                            crate::tray::shutdown();
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Some(_) => keep = false,
                        None => {}
                    }
                });
            }
        }

        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }
}

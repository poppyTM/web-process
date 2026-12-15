use gpui_kit::component::{
    button::{Button, ButtonVariants},
    chart::LineChart,
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    label::Label,
    switch::Switch,
    ActiveTheme, IconName, Sizable, WindowExt,
};
use gpui_kit::{
    div, prelude::FluentBuilder as _, px, AppContext as _, Context, Entity, Hsla,
    InteractiveElement as _, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement as _, Styled, Subscription, Task, Window,
};

use crate::core::app_configuration::{
    load_configuration, save_configuration, AppConfiguration, ConfigurationSaveError,
    CustomProcessNickname,
};
use crate::core::filter_criteria::{apply_filter_criteria, friendly_process_name, FilterCriteria};
use crate::core::interface_catalog::{coded, InterfaceCatalog, InterfaceLanguage};
use crate::core::process_kind::ProcessKind;
use crate::core::process_record::{
    ExecutionState, ManagedProcessStatus, PortBinding, ProcessListItem, ProtocolKind,
};
use crate::core::project_nickname::nickname_key;
use crate::core::restart_command::{build_restart_spec, split_command_line, RestartCommandSpec};
use crate::core::selection::{gesture_from_modifiers, ProcessSelection};
use crate::core::visible_columns::ColumnKind;
use crate::features::process_manager::formatting::{
    format_bytes, format_clock_time, format_date_time, format_duration, format_system_uptime,
    format_transfer_rate,
};
use crate::features::process_manager::managed_processes::ManagedProcessesState;
use crate::infrastructure::process_control::{
    current_unix_seconds, is_running_with_elevated_privileges, open_url_in_browser, read_tail_lines,
};
use crate::infrastructure::system_snapshot::{SystemCollector, SystemSnapshot};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivePage {
    Dashboard,
    Traffic,
    Logs,
    Configuration,
}

#[derive(Clone, Copy)]
enum SidebarDestination {
    Dashboard,
    WebProcesses,
    Traffic,
    Logs,
    Configuration,
}

struct SidebarLink {
    destination: SidebarDestination,
    label: String,
    icon: IconName,
    badge_count: Option<usize>,
    is_active: bool,
    icon_rail: bool,
}

#[derive(Clone)]
struct BandwidthSample {
    sample_index: usize,
    download_megabits_per_second: f64,
    upload_megabits_per_second: f64,
}

#[derive(Clone)]
enum PendingDialog {
    ProcessDetails(u64),
    ConfirmKill(u64),
    ChangePort(u64),
    ProcessOutput(u64),
    NewProcess,
    ChangeNickname(u64),
    ConfirmKillMany(Vec<u64>),
}

const MAXIMUM_BANDWIDTH_SAMPLES: usize = 90;

fn canvas_fill() -> Hsla {
    gpui_kit::hsla(220.0 / 360.0, 0.33, 0.965, 1.0)
}

fn card_fill() -> Hsla {
    gpui_kit::white()
}

fn hairline() -> Hsla {
    gpui_kit::hsla(220.0 / 360.0, 0.16, 0.90, 1.0)
}

fn ink() -> Hsla {
    gpui_kit::hsla(222.0 / 360.0, 0.32, 0.16, 1.0)
}

fn muted_ink() -> Hsla {
    gpui_kit::hsla(215.0 / 360.0, 0.14, 0.46, 1.0)
}

fn accent() -> Hsla {
    gpui_kit::hsla(221.0 / 360.0, 0.83, 0.53, 1.0)
}

fn accent_soft() -> Hsla {
    gpui_kit::hsla(217.0 / 360.0, 0.90, 0.96, 1.0)
}

fn good() -> Hsla {
    gpui_kit::hsla(142.0 / 360.0, 0.64, 0.38, 1.0)
}

fn good_soft() -> Hsla {
    gpui_kit::hsla(142.0 / 360.0, 0.55, 0.94, 1.0)
}

fn viewport_width(window: &Window) -> f32 {
    window.viewport_size().width.as_f32()
}

fn action_column_width(compact_actions: bool) -> f32 {
    if compact_actions {
        168.0
    } else {
        232.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PresentedColumn {
    Regular(ColumnKind),
    CpuAndMemory,
}

fn presented_columns(columns: &[ColumnKind], viewport_width: f32) -> Vec<PresentedColumn> {
    let hide_secondary = viewport_width < 1560.0;
    let hide_address = viewport_width < 1100.0;
    let merges_usage =
        columns.contains(&ColumnKind::CpuUsage) && columns.contains(&ColumnKind::MemoryUsage);
    let mut presented = Vec::new();
    for column in columns {
        if hide_secondary
            && matches!(
                column,
                ColumnKind::ThreadCount | ColumnKind::ConnectionCount | ColumnKind::RunningTime
            )
        {
            continue;
        }
        if hide_address && *column == ColumnKind::Address {
            continue;
        }
        if merges_usage && *column == ColumnKind::MemoryUsage {
            continue;
        }
        if merges_usage && *column == ColumnKind::CpuUsage {
            presented.push(PresentedColumn::CpuAndMemory);
            continue;
        }
        presented.push(PresentedColumn::Regular(*column));
    }
    presented
}

fn presented_column_width(column: PresentedColumn) -> f32 {
    match column {
        PresentedColumn::CpuAndMemory => 148.0,
        PresentedColumn::Regular(kind) => column_width(kind),
    }
}

fn selection_mark(selected: bool) -> gpui_kit::Div {
    let mark = div()
        .w(px(14.0))
        .h(px(14.0))
        .flex_none()
        .rounded(px(3.0))
        .border_1()
        .border_color(accent());
    if selected {
        mark.bg(accent())
    } else {
        mark
    }
}

fn with_card_surface<Element: Styled + ParentElement>(element: Element) -> Element {
    element
        .bg(card_fill())
        .border_1()
        .border_color(hairline())
        .rounded(px(12.0))
        .shadow_sm()
}

pub struct ProcessManagerView {
    processes_state: ManagedProcessesState,
    configuration: AppConfiguration,
    interface: InterfaceCatalog,
    search_text: String,
    search_input: Entity<InputState>,
    active_page: ActivePage,
    selection: ProcessSelection,
    pending_dialog: Option<PendingDialog>,
    dialog_port_input: Option<Entity<InputState>>,
    spawn_command_input: Option<Entity<InputState>>,
    spawn_directory_input: Option<Entity<InputState>>,
    spawn_port_input: Option<Entity<InputState>>,
    nickname_input: Option<Entity<InputState>>,
    bandwidth_history: Vec<BandwidthSample>,
    next_bandwidth_sample_index: usize,
    latest_snapshot: Option<SystemSnapshot>,
    session_received_bytes_at_start: Option<u64>,
    session_transmitted_bytes_at_start: Option<u64>,
    has_completed_first_snapshot: bool,
    is_elevated: bool,
    force_refresh_counter: u64,
    _subscriptions: Vec<Subscription>,
    _refresh_task: Task<()>,
}

fn status_badge_colors(status: ManagedProcessStatus) -> (Hsla, Hsla) {
    match status {
        ManagedProcessStatus::Running => (good_soft(), good()),
        ManagedProcessStatus::Paused => (
            gpui_kit::hsla(0.11, 0.85, 0.55, 0.25),
            gpui_kit::hsla(0.09, 0.9, 0.3, 1.0),
        ),
        ManagedProcessStatus::Stopped => (
            gpui_kit::hsla(0.6, 0.08, 0.6, 0.25),
            gpui_kit::hsla(0.6, 0.05, 0.42, 1.0),
        ),
    }
}

fn column_width(column: ColumnKind) -> f32 {
    match column {
        ColumnKind::Process => 250.0,
        ColumnKind::LocalPort => 140.0,
        ColumnKind::Protocol => 105.0,
        ColumnKind::Address => 150.0,
        ColumnKind::CpuUsage => 95.0,
        ColumnKind::MemoryUsage => 160.0,
        ColumnKind::ThreadCount => 85.0,
        ColumnKind::ConnectionCount => 100.0,
        ColumnKind::RunningTime => 105.0,
        ColumnKind::Status => 110.0,
    }
}

fn listening_port_labels(
    record: &crate::core::process_record::ProcessRecord,
    stopped_suffix: &str,
) -> String {
    if record.ports.is_empty() {
        return "—".to_string();
    }
    let mut labels: Vec<String> = Vec::new();
    for binding in &record.ports {
        if binding.is_listening {
            labels.push(format!(":{}", binding.port));
        }
    }
    if labels.is_empty() {
        record
            .ports
            .iter()
            .map(|binding| format!(":{}", binding.port) + stopped_suffix)
            .collect::<Vec<String>>()
            .join(" / ")
    } else {
        labels.join(" / ")
    }
}

fn unique_protocols(bindings: &[PortBinding]) -> String {
    let mut protocols: Vec<&str> = Vec::new();
    for binding in bindings {
        let label = binding.protocol.label();
        if !protocols.contains(&label) {
            protocols.push(label);
        }
    }
    if protocols.is_empty() {
        "—".to_string()
    } else {
        protocols.join("/")
    }
}

fn unique_addresses(bindings: &[PortBinding]) -> String {
    let mut addresses: Vec<&str> = Vec::new();
    for binding in bindings {
        if !addresses.contains(&binding.address.as_str()) {
            addresses.push(&binding.address);
        }
    }
    if addresses.is_empty() {
        "—".to_string()
    } else {
        addresses.join(", ")
    }
}

impl ProcessManagerView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let configuration = load_configuration();
        let interface = InterfaceCatalog::for_language(configuration.language);
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(interface.phrase("search_placeholder").to_string())
        });
        let search_subscription = cx.subscribe_in(
            &search_input,
            window,
            |this: &mut Self, input_state, event, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_text = input_state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );

        let refresh_task = cx.spawn_in(window, async move |this, cx| {
            let mut collector = SystemCollector::new();
            let mut last_seen_force_refresh_counter: u64 = 0;
            let mut elapsed_since_last_collection = std::time::Duration::ZERO;
            loop {
                let (refresh_interval_seconds, force_refresh_counter) = this
                    .update(cx, |view, _cx| {
                        (
                            view.configuration.refresh_interval_seconds,
                            view.force_refresh_counter,
                        )
                    })
                    .unwrap_or((2, 0));
                let is_force_refresh = force_refresh_counter != last_seen_force_refresh_counter;
                last_seen_force_refresh_counter = force_refresh_counter;
                let interval = std::time::Duration::from_secs(refresh_interval_seconds.max(1));
                if !is_force_refresh && elapsed_since_last_collection < interval {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(200))
                        .await;
                    elapsed_since_last_collection += std::time::Duration::from_millis(200);
                    continue;
                }
                let (returned_collector, snapshot) = cx
                    .background_executor()
                    .spawn(async move {
                        let snapshot = collector.collect();
                        (collector, snapshot)
                    })
                    .await;
                collector = returned_collector;
                elapsed_since_last_collection = std::time::Duration::ZERO;
                let _ = this.update(cx, |view, cx| {
                    view.apply_snapshot(snapshot);
                    cx.notify();
                });
            }
        });

        let mut processes_state = ManagedProcessesState::new();
        processes_state.set_custom_nicknames(&configuration.custom_process_nicknames);
        Self {
            processes_state,
            configuration,
            interface,
            search_text: String::new(),
            search_input,
            active_page: ActivePage::Dashboard,
            selection: ProcessSelection::default(),
            pending_dialog: None,
            dialog_port_input: None,
            spawn_command_input: None,
            spawn_directory_input: None,
            spawn_port_input: None,
            nickname_input: None,
            bandwidth_history: Vec::new(),
            next_bandwidth_sample_index: 0,
            latest_snapshot: None,
            session_received_bytes_at_start: None,
            session_transmitted_bytes_at_start: None,
            has_completed_first_snapshot: false,
            is_elevated: is_running_with_elevated_privileges(),
            force_refresh_counter: 0,
            _subscriptions: vec![search_subscription],
            _refresh_task: refresh_task,
        }
    }

    fn apply_snapshot(&mut self, snapshot: SystemSnapshot) {
        if self.session_received_bytes_at_start.is_none() {
            self.session_received_bytes_at_start = Some(snapshot.network.total_received_bytes);
            self.session_transmitted_bytes_at_start =
                Some(snapshot.network.total_transmitted_bytes);
        }
        let sample = BandwidthSample {
            sample_index: self.next_bandwidth_sample_index,
            download_megabits_per_second: snapshot.network.download_bytes_per_second * 8.0
                / 1_000_000.0,
            upload_megabits_per_second: snapshot.network.upload_bytes_per_second * 8.0
                / 1_000_000.0,
        };
        self.next_bandwidth_sample_index = self.next_bandwidth_sample_index.saturating_add(1);
        self.bandwidth_history.push(sample);
        if self.bandwidth_history.len() > MAXIMUM_BANDWIDTH_SAMPLES {
            let excess = self.bandwidth_history.len() - MAXIMUM_BANDWIDTH_SAMPLES;
            self.bandwidth_history.drain(0..excess);
        }
        self.processes_state.merge_snapshot(&snapshot);
        self.prune_selection();
        self.latest_snapshot = Some(snapshot);
        self.has_completed_first_snapshot = true;
    }

    fn current_filter_criteria(&self) -> FilterCriteria {
        FilterCriteria {
            search_text: self.search_text.clone(),
            show_only_web_processes: self.configuration.show_only_web_processes,
            show_stopped_processes: self.configuration.show_stopped_processes,
            show_processes_without_ports: self.configuration.show_processes_without_ports,
            protocol_filter: None,
            sort_column: self.configuration.sort_column,
            sort_is_ascending: self.configuration.sort_is_ascending,
        }
    }

    fn visible_items(&self) -> Vec<ProcessListItem> {
        apply_filter_criteria(
            &self.processes_state.list_items(),
            &self.current_filter_criteria(),
        )
    }

    fn t(&self, key: &str) -> SharedString {
        self.interface.phrase(key).to_string().into()
    }

    fn tf(&self, key: &str, fields: &[(&str, &str)]) -> String {
        self.interface.fill(key, fields)
    }

    fn persist_configuration(&mut self) {
        self.configuration.sanitize();
        if let Err(error) = save_configuration(&self.configuration) {
            let detail = match error {
                ConfigurationSaveError::CreateDirectory { path, detail } => {
                    self.tf("config_dir_failed", &[("path", &path), ("detail", &detail)])
                }
                ConfigurationSaveError::Serialize { detail } => {
                    self.tf("config_serialize_failed", &[("detail", &detail)])
                }
                ConfigurationSaveError::Write { path, detail } => self.tf(
                    "config_write_failed",
                    &[("path", &path), ("detail", &detail)],
                ),
            };
            self.processes_state
                .log(self.tf("config_save_failed", &[("detail", &detail)]));
        }
    }

    fn run_result(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        result: Result<String, String>,
    ) {
        match result {
            Ok(message) => {
                let message = self.interface.present(&message);
                if message.is_empty() {
                    cx.notify();
                    return;
                }
                window.push_notification(
                    gpui_kit::component::notification::Notification::success(message)
                        .title(self.t("app_name")),
                    cx,
                );
            }
            Err(message) => {
                let message = self.interface.present(&message);
                self.processes_state
                    .log(self.tf("error_prefix", &[("detail", &message)]));
                window.push_notification(
                    gpui_kit::component::notification::Notification::error(message)
                        .title(self.t("app_name")),
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn prune_selection(&mut self) {
        let live_keys: Vec<u64> = self
            .processes_state
            .list_items()
            .iter()
            .map(|item| item.entry_key)
            .collect();
        self.selection.retain_live(&live_keys);
    }

    fn select_entry(&mut self, entry_key: u64, shift_held: bool, toggle_held: bool) {
        let visible_keys: Vec<u64> = self
            .visible_items()
            .iter()
            .map(|item| item.entry_key)
            .collect();
        self.selection.apply(
            &visible_keys,
            entry_key,
            gesture_from_modifiers(shift_held, toggle_held),
        );
    }

    fn toggle_visible_selection(&mut self) {
        let visible_keys: Vec<u64> = self
            .visible_items()
            .iter()
            .map(|item| item.entry_key)
            .collect();
        let all_selected = !visible_keys.is_empty()
            && visible_keys.iter().all(|key| self.selection.contains(*key));
        if all_selected {
            self.selection.clear();
        } else {
            self.selection.select_visible(&visible_keys);
        }
    }

    fn run_on_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl Fn(&mut ManagedProcessesState, u64) -> Result<String, String>,
    ) {
        let keys = self.selection.keys.clone();
        let mut completed = 0usize;
        let mut failed = 0usize;
        for key in keys {
            match action(&mut self.processes_state, key) {
                Ok(_) => completed += 1,
                Err(message) => {
                    failed += 1;
                    let message = self.interface.present(&message);
                    self.processes_state
                        .log(self.tf("error_prefix", &[("detail", &message)]));
                }
            }
        }
        self.prune_selection();
        let summary = self.tf(
            "bulk_summary",
            &[
                ("ok", &completed.to_string()),
                ("fail", &failed.to_string()),
            ],
        );
        self.run_result(window, cx, Ok(summary));
    }

    fn set_language(
        &mut self,
        language: InterfaceLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.configuration.language = language;
        self.interface = InterfaceCatalog::for_language(language);
        let placeholder = self.interface.phrase("search_placeholder").to_string();
        self.search_input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
        window.set_window_title(self.interface.phrase("window_title"));
        self.persist_configuration();
        cx.notify();
    }

    fn column_phrase(&self, column: ColumnKind) -> String {
        self.interface
            .phrase(match column {
                ColumnKind::Process => "col_process",
                ColumnKind::LocalPort => "col_local_port",
                ColumnKind::Protocol => "col_protocol",
                ColumnKind::Address => "col_address",
                ColumnKind::CpuUsage => "col_cpu",
                ColumnKind::MemoryUsage => "col_memory",
                ColumnKind::ThreadCount => "col_threads",
                ColumnKind::ConnectionCount => "col_connections",
                ColumnKind::RunningTime => "col_running_time",
                ColumnKind::Status => "col_status",
            })
            .to_string()
    }

    fn status_phrase(&self, status: ManagedProcessStatus) -> String {
        self.interface
            .phrase(match status {
                ManagedProcessStatus::Running => "status_running",
                ManagedProcessStatus::Paused => "status_paused",
                ManagedProcessStatus::Stopped => "status_stopped",
            })
            .to_string()
    }

    fn kind_phrase(&self, kind: ProcessKind) -> String {
        self.interface
            .phrase(match kind {
                ProcessKind::Node => "kind_node",
                ProcessKind::Npm => "kind_npm",
                ProcessKind::Pnpm => "kind_pnpm",
                ProcessKind::Yarn => "kind_yarn",
                ProcessKind::Bun => "kind_bun",
                ProcessKind::Deno => "kind_deno",
                ProcessKind::Npx => "kind_npx",
                ProcessKind::Python => "kind_python",
                ProcessKind::Go => "kind_go",
                ProcessKind::Docker => "kind_docker",
                ProcessKind::Nginx => "kind_nginx",
                ProcessKind::Apache => "kind_apache",
                ProcessKind::Caddy => "kind_caddy",
                ProcessKind::Java => "kind_java",
                ProcessKind::Php => "kind_php",
                ProcessKind::Ruby => "kind_ruby",
                ProcessKind::Dotnet => "kind_dotnet",
                ProcessKind::RustServer => "kind_rust",
                ProcessKind::Database => "kind_database",
                ProcessKind::NextApplication => "kind_next",
                ProcessKind::ViteApplication => "kind_vite",
                ProcessKind::Other => "kind_other",
            })
            .to_string()
    }

    fn display_name(&self, item: &ProcessListItem) -> String {
        let name = friendly_process_name(item);
        let kind_label = item.record.kind.label();
        name.replacen(kind_label, &self.kind_phrase(item.record.kind), 1)
    }

    fn nickname_source_phrase(&self, source: &str) -> String {
        match source {
            "git" => self.interface.phrase("source_git").to_string(),
            "folder" => self.interface.phrase("source_folder").to_string(),
            "script" => self.interface.phrase("source_script").to_string(),
            other => other.to_string(),
        }
    }

    fn handle_sort_click(&mut self, column: ColumnKind, cx: &mut Context<Self>) {
        if self.configuration.sort_column == column {
            self.configuration.sort_is_ascending = !self.configuration.sort_is_ascending;
        } else {
            self.configuration.sort_column = column;
            self.configuration.sort_is_ascending = matches!(
                column,
                ColumnKind::Process | ColumnKind::LocalPort | ColumnKind::Status
            );
        }
        self.persist_configuration();
        cx.notify();
    }

    fn open_change_port_dialog(
        &mut self,
        entry_key: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_port = self
            .processes_state
            .get_process(entry_key)
            .and_then(|entry| entry.record.primary_port());
        let default_value = current_port.map_or_else(String::new, |port| port.to_string());
        self.dialog_port_input = Some(cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.t("port_placeholder"))
                .default_value(default_value)
        }));
        self.pending_dialog = Some(PendingDialog::ChangePort(entry_key));
        cx.notify();
    }

    fn open_new_process_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current_directory = std::env::current_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.spawn_command_input = Some(
            cx.new(|cx| InputState::new(window, cx).placeholder(self.t("command_placeholder"))),
        );
        self.spawn_directory_input = Some(cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.t("workdir_placeholder"))
                .default_value(current_directory)
        }));
        self.spawn_port_input = Some(cx.new(|cx| {
            InputState::new(window, cx).placeholder(self.t("port_optional_placeholder"))
        }));
        self.pending_dialog = Some(PendingDialog::NewProcess);
        cx.notify();
    }

    fn confirm_change_port(&mut self, entry_key: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input_entity) = self.dialog_port_input.clone() else {
            return;
        };
        let entered_text = input_entity.read(cx).value().to_string();
        let Ok(new_port) = entered_text.trim().parse::<u16>() else {
            let error_message = self.t("invalid_port").to_string();
            self.run_result(window, cx, Err(error_message));
            return;
        };
        if new_port == 0 {
            self.run_result(window, cx, Err(self.t("port_zero").to_string()));
            return;
        }
        self.pending_dialog = None;
        self.dialog_port_input = None;
        let result = self
            .processes_state
            .restart(entry_key, Some(new_port), &self.interface);
        self.run_result(window, cx, result);
    }

    fn confirm_new_process(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(command_entity), Some(directory_entity), Some(port_entity)) = (
            self.spawn_command_input.clone(),
            self.spawn_directory_input.clone(),
            self.spawn_port_input.clone(),
        ) else {
            return;
        };
        let command_line = command_entity.read(cx).value().to_string();
        let working_directory = directory_entity.read(cx).value().to_string();
        let port_text = port_entity.read(cx).value().to_string();
        let parsed_port: Option<u16> = if port_text.trim().is_empty() {
            None
        } else {
            match port_text.trim().parse::<u16>() {
                Ok(port) if port > 0 => Some(port),
                _ => {
                    self.run_result(window, cx, Err(self.t("invalid_optional_port").to_string()));
                    return;
                }
            }
        };
        let arguments = match split_command_line(&command_line) {
            Ok(arguments) => arguments,
            Err(message) => {
                self.run_result(window, cx, Err(message));
                return;
            }
        };
        let Some(program) = arguments.first().cloned() else {
            return;
        };
        let mut environment_variables: Vec<(String, String)> = Vec::new();
        if let Some(port) = parsed_port {
            environment_variables.push(("PORT".to_string(), port.to_string()));
        }
        let specification = RestartCommandSpec {
            program,
            arguments: arguments.iter().skip(1).cloned().collect(),
            environment_variables,
            port_strategy_description: parsed_port
                .map(|port| self.tf("strategy_port_env", &[("port", &port.to_string())]))
                .unwrap_or_else(|| self.t("no_defined_port").to_string()),
        };
        self.pending_dialog = None;
        self.spawn_command_input = None;
        self.spawn_directory_input = None;
        self.spawn_port_input = None;
        let result = self.processes_state.spawn_new_process(
            specification,
            working_directory.trim().to_string(),
            parsed_port,
            &self.interface,
        );
        self.run_result(window, cx, result);
    }

    fn render_header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = viewport_width(window);
        let show_status = width >= 1180.0;
        let compact_button = width < 860.0;
        let snapshot = self.latest_snapshot.clone();
        let host_name = snapshot
            .as_ref()
            .map(|snapshot| snapshot.host_name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.t("this_machine").to_string());
        let uptime_label = snapshot
            .as_ref()
            .map(|snapshot| format_system_uptime(snapshot.system_uptime_seconds))
            .unwrap_or_else(|| "—".to_string());
        let listening_port_count = self
            .processes_state
            .list_items()
            .iter()
            .filter(|item| item.managed_status == ManagedProcessStatus::Running)
            .map(|item| {
                item.record
                    .ports
                    .iter()
                    .filter(|binding| binding.is_listening)
                    .count()
            })
            .sum::<usize>();
        let traffic_label = snapshot
            .as_ref()
            .map(|snapshot| {
                format!(
                    "{} ↓  {} ↑",
                    format_transfer_rate(snapshot.network.download_bytes_per_second),
                    format_transfer_rate(snapshot.network.upload_bytes_per_second)
                )
            })
            .unwrap_or_else(|| "—".to_string());
        let online = snapshot.is_some();

        let mut new_process = Button::new("new-process")
            .primary()
            .icon(IconName::Plus)
            .small()
            .on_click(cx.listener(|this, _event, window, cx| {
                this.open_new_process_dialog(window, cx);
            }));
        if !compact_button {
            new_process = new_process.label(self.t("new_process"));
        }

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_4()
            .h(px(64.0))
            .flex_none()
            .bg(card_fill())
            .border_b_1()
            .border_color(hairline())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .justify_center()
                    .gap(px(2.0))
                    .w(px(36.0))
                    .h(px(36.0))
                    .pb(px(7.0))
                    .rounded(px(10.0))
                    .bg(accent())
                    .flex_none()
                    .child(
                        div()
                            .w(px(4.0))
                            .h(px(10.0))
                            .rounded_full()
                            .bg(gpui_kit::white()),
                    )
                    .child(
                        div()
                            .w(px(4.0))
                            .h(px(16.0))
                            .rounded_full()
                            .bg(gpui_kit::white()),
                    )
                    .child(
                        div()
                            .w(px(4.0))
                            .h(px(12.0))
                            .rounded_full()
                            .bg(gpui_kit::white()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .child(
                        Label::new(self.t("app_name"))
                            .text_base()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(ink()),
                    )
                    .child(
                        Label::new(self.t("app_subtitle"))
                            .text_xs()
                            .text_color(muted_ink()),
                    ),
            )
            .when(show_status, |header| {
                header.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .ml_2()
                        .child(self.header_status_chip(
                            "header-host",
                            self.tf("host_chip", &[("value", &host_name)]),
                            if online { good() } else { muted_ink() },
                        ))
                        .child(self.header_status_chip(
                            "header-uptime",
                            self.tf("uptime_chip", &[("value", &uptime_label)]),
                            muted_ink(),
                        ))
                        .child(self.header_status_chip(
                            "header-ports",
                            self.tf(
                                "ports_chip",
                                &[("value", &listening_port_count.to_string())],
                            ),
                            muted_ink(),
                        ))
                        .child(self.header_status_chip(
                            "header-traffic",
                            self.tf("traffic_chip", &[("value", &traffic_label)]),
                            muted_ink(),
                        )),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .w(px(if width < 1180.0 { 168.0 } else { 220.0 }))
                    .flex_none()
                    .child(Input::new(&self.search_input)),
            )
            .child(
                Button::new("refresh-now")
                    .icon(IconName::RotateCw)
                    .tooltip(self.t("refresh_tooltip"))
                    .small()
                    .ghost()
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.force_refresh_counter = this.force_refresh_counter.saturating_add(1);
                        this.processes_state.log(coded("scan_requested", &[]));
                        cx.notify();
                    })),
            )
            .child(new_process)
    }

    fn header_status_chip(&self, identity: &str, text: String, color: Hsla) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(color))
            .child(
                Label::new(text.to_string())
                    .id(SharedString::from(identity.to_string()))
                    .text_xs()
                    .text_color(color),
            )
    }

    fn render_sidebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = viewport_width(window);
        let icon_rail = width < 980.0;
        let web_process_count = self
            .processes_state
            .list_items()
            .iter()
            .filter(|item| item.record.kind.is_web_process())
            .count();
        let dashboard_active = self.active_page == ActivePage::Dashboard
            && !self.configuration.show_only_web_processes;
        let web_active =
            self.active_page == ActivePage::Dashboard && self.configuration.show_only_web_processes;
        div()
            .flex()
            .flex_col()
            .w(px(if icon_rail { 68.0 } else { 228.0 }))
            .h_full()
            .flex_none()
            .bg(card_fill())
            .border_r_1()
            .border_color(hairline())
            .p_3()
            .gap_1()
            .child(self.render_sidebar_link(
                cx,
                SidebarLink {
                    destination: SidebarDestination::Dashboard,
                    label: self.t("sidebar_dashboard").to_string(),
                    icon: IconName::LayoutDashboard,
                    badge_count: None,
                    is_active: dashboard_active,
                    icon_rail,
                },
            ))
            .child(self.render_sidebar_link(
                cx,
                SidebarLink {
                    destination: SidebarDestination::WebProcesses,
                    label: self.t("sidebar_web").to_string(),
                    icon: IconName::Cpu,
                    badge_count: Some(web_process_count),
                    is_active: web_active,
                    icon_rail,
                },
            ))
            .child(self.render_sidebar_link(
                cx,
                SidebarLink {
                    destination: SidebarDestination::Traffic,
                    label: self.t("sidebar_traffic").to_string(),
                    icon: IconName::ChartPie,
                    badge_count: None,
                    is_active: self.active_page == ActivePage::Traffic,
                    icon_rail,
                },
            ))
            .child(self.render_sidebar_link(
                cx,
                SidebarLink {
                    destination: SidebarDestination::Logs,
                    label: self.t("sidebar_logs").to_string(),
                    icon: IconName::FileText,
                    badge_count: None,
                    is_active: self.active_page == ActivePage::Logs,
                    icon_rail,
                },
            ))
            .child(self.render_sidebar_link(
                cx,
                SidebarLink {
                    destination: SidebarDestination::Configuration,
                    label: self.t("sidebar_settings").to_string(),
                    icon: IconName::Settings,
                    badge_count: None,
                    is_active: self.active_page == ActivePage::Configuration,
                    icon_rail,
                },
            ))
            .child(div().h(px(8.0)))
            .child(div().h(px(1.0)).bg(hairline()))
            .child(div().h(px(8.0)))
            .when(!icon_rail, |sidebar| {
                sidebar.child(
                    Label::new(self.t("filters"))
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(muted_ink()),
                )
            })
            .child({
                let mut toggle = Switch::new("only-web-toggle")
                    .xsmall()
                    .color(accent())
                    .tooltip(self.t("only_web_tooltip"))
                    .checked(self.configuration.show_only_web_processes)
                    .on_change(cx.listener(|this, checked, _window, cx| {
                        this.configuration.show_only_web_processes = *checked;
                        this.persist_configuration();
                        cx.notify();
                    }));
                if !icon_rail {
                    toggle = toggle.label(self.t("only_web"));
                }
                toggle
            })
            .child({
                let mut toggle = Switch::new("show-stopped-toggle")
                    .xsmall()
                    .color(accent())
                    .tooltip(self.t("show_stopped_tooltip"))
                    .checked(self.configuration.show_stopped_processes)
                    .on_change(cx.listener(|this, checked, _window, cx| {
                        this.configuration.show_stopped_processes = *checked;
                        this.persist_configuration();
                        cx.notify();
                    }));
                if !icon_rail {
                    toggle = toggle.label(self.t("show_stopped"));
                }
                toggle
            })
            .child({
                let mut toggle = Switch::new("show-without-ports-toggle")
                    .xsmall()
                    .color(accent())
                    .tooltip(self.t("show_without_ports_tooltip"))
                    .checked(self.configuration.show_processes_without_ports)
                    .on_change(cx.listener(|this, checked, _window, cx| {
                        this.configuration.show_processes_without_ports = *checked;
                        this.persist_configuration();
                        cx.notify();
                    }));
                if !icon_rail {
                    toggle = toggle.label(self.t("show_without_ports"));
                }
                toggle
            })
            .child(div().flex_1())
            .when(!icon_rail, |sidebar| {
                sidebar.child(self.render_system_summary(cx))
            })
            .when(
                !icon_rail && !self.is_elevated && cfg!(target_os = "linux"),
                |sidebar| {
                    sidebar.child(
                        Label::new(self.t("sudo_hint"))
                            .text_xs()
                            .text_color(muted_ink()),
                    )
                },
            )
    }

    fn render_sidebar_link(&self, cx: &mut Context<Self>, link: SidebarLink) -> impl IntoElement {
        let SidebarLink {
            destination,
            label,
            icon,
            badge_count,
            is_active,
            icon_rail,
        } = link;
        let row_id = SharedString::from(format!("sidebar-{label}"));
        let label_color = if is_active { accent() } else { ink() };
        div()
            .id(row_id)
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(36.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .text_color(label_color)
            .when(is_active, |element| element.bg(accent_soft()))
            .child(div().flex_none().text_color(label_color).child(icon))
            .when(!icon_rail, |row| {
                row.child(
                    Label::new(label.to_string())
                        .id(SharedString::from(format!("sidebar-label-{label}")))
                        .text_sm()
                        .text_color(label_color),
                )
                .child(div().flex_1())
                .child(match badge_count {
                    Some(count) => div()
                        .px_2()
                        .rounded_full()
                        .bg(gpui_kit::hsla(220.0 / 360.0, 0.16, 0.94, 1.0))
                        .child(
                            Label::new(count.to_string())
                                .id(SharedString::from(format!("sidebar-badge-{label}")))
                                .text_xs()
                                .text_color(muted_ink()),
                        )
                        .into_any_element(),
                    None => div().into_any_element(),
                })
            })
            .on_click(cx.listener(move |this, _event, _window, cx| {
                match destination {
                    SidebarDestination::Dashboard => {
                        this.active_page = ActivePage::Dashboard;
                        this.configuration.show_only_web_processes = false;
                        this.persist_configuration();
                    }
                    SidebarDestination::WebProcesses => {
                        this.active_page = ActivePage::Dashboard;
                        this.configuration.show_only_web_processes = true;
                        this.persist_configuration();
                    }
                    SidebarDestination::Traffic => this.active_page = ActivePage::Traffic,
                    SidebarDestination::Logs => this.active_page = ActivePage::Logs,
                    SidebarDestination::Configuration => {
                        this.active_page = ActivePage::Configuration
                    }
                }
                cx.notify();
            }))
    }

    fn render_system_summary(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let (status_label, cpu_label, status_color) = match &self.latest_snapshot {
            Some(snapshot) => {
                let memory_percent = if snapshot.total_memory_bytes > 0 {
                    snapshot.used_memory_bytes as f64 / snapshot.total_memory_bytes as f64 * 100.0
                } else {
                    0.0
                };
                (
                    self.t("status_online").to_string(),
                    self.tf(
                        "cpu_ram_line",
                        &[
                            ("cpu", &format!("{:.0}", snapshot.system_cpu_percent)),
                            ("ram", &format!("{:.0}", memory_percent)),
                        ],
                    ),
                    good(),
                )
            }
            None => (
                self.t("status_collecting").to_string(),
                self.t("cpu_ram_unknown").to_string(),
                muted_ink(),
            ),
        };
        let host_name = self
            .latest_snapshot
            .as_ref()
            .map(|snapshot| snapshot.host_name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.t("this_machine").to_string());
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(hairline())
            .child(
                Label::new(host_name)
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(ink()),
            )
            .child(Label::new(cpu_label).text_xs().text_color(muted_ink()))
            .child(
                Label::new(match &self.latest_snapshot {
                    Some(snapshot) => self.tf(
                        "updated_at",
                        &[(
                            "time",
                            &format_clock_time(snapshot.collected_at_unix_seconds),
                        )],
                    ),
                    None => self.t("updated_unknown").to_string(),
                })
                .text_xs()
                .text_color(muted_ink()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(status_color))
                    .child(Label::new(status_label).text_xs().text_color(status_color)),
            )
    }

    fn render_stat_card(
        &self,
        _cx: &mut Context<Self>,
        title: SharedString,
        main_value: String,
        detail_lines: Vec<String>,
    ) -> impl IntoElement {
        let mut card = with_card_surface(
            div()
                .id(SharedString::from(format!("stat-card-{title}")))
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(210.0))
                .gap_1()
                .p_4(),
        )
        .child(
            Label::new(title.to_string())
                .id(SharedString::from(format!("stat-title-{title}")))
                .text_xs()
                .text_color(muted_ink()),
        )
        .child(
            Label::new(main_value)
                .id(SharedString::from(format!("stat-value-{title}")))
                .text_lg()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(ink()),
        );
        for (line_index, line) in detail_lines.into_iter().enumerate() {
            card = card.child(
                Label::new(line)
                    .id(SharedString::from(format!("stat-{title}-{line_index}")))
                    .text_xs()
                    .text_color(muted_ink()),
            );
        }
        card
    }

    fn render_cards_row(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let running_count = self.processes_state.running_process_count();
        let stopped_count = self.processes_state.stopped_process_count();
        let items = self.processes_state.list_items();
        let tcp_count = items
            .iter()
            .flat_map(|item| item.record.ports.iter())
            .filter(|binding| binding.is_listening && binding.protocol == ProtocolKind::Tcp)
            .count();
        let udp_count = items
            .iter()
            .flat_map(|item| item.record.ports.iter())
            .filter(|binding| binding.is_listening && binding.protocol == ProtocolKind::Udp)
            .count();
        let (download_label, upload_label, peak_label) = match &self.latest_snapshot {
            Some(snapshot) => (
                format_transfer_rate(snapshot.network.download_bytes_per_second),
                format_transfer_rate(snapshot.network.upload_bytes_per_second),
                self.bandwidth_history
                    .iter()
                    .map(|sample| sample.download_megabits_per_second)
                    .fold(0.0f64, f64::max),
            ),
            None => ("—".to_string(), "—".to_string(), 0.0),
        };
        let connection_count: u32 = items
            .iter()
            .filter_map(|item| item.record.connection_count)
            .sum();
        let paused_count = items
            .iter()
            .filter(|item| item.managed_status == ManagedProcessStatus::Paused)
            .count();
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap_3()
            .child(
                self.summary_card(
                    self.t("card_active_processes"),
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(self.metric_line(
                            "metric-running",
                            good(),
                            self.tf("running_count", &[("count", &running_count.to_string())]),
                            true,
                        ))
                        .child(self.metric_line(
                            "metric-stopped",
                            muted_ink(),
                            self.tf("stopped_count", &[("count", &stopped_count.to_string())]),
                            false,
                        ))
                        .child(
                            Label::new(self.tf(
                                "paused_listed",
                                &[
                                    ("paused", &paused_count.to_string()),
                                    ("listed", &items.len().to_string()),
                                ],
                            ))
                            .id("metric-paused")
                            .text_xs()
                            .text_color(muted_ink()),
                        ),
                ),
            )
            .child(
                self.summary_card(
                    self.t("card_listening_ports"),
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            Label::new(self.tf(
                                "tcp_udp",
                                &[
                                    ("tcp", &tcp_count.to_string()),
                                    ("udp", &udp_count.to_string()),
                                ],
                            ))
                            .id("metric-ports")
                            .text_lg()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(ink()),
                        )
                        .child(
                            Label::new(self.t("listening_detail"))
                                .id("metric-ports-detail")
                                .text_xs()
                                .text_color(muted_ink()),
                        ),
                ),
            )
            .child(
                self.summary_card(
                    self.t("card_bandwidth"),
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            Label::new(self.tf(
                                "down_up",
                                &[("down", &download_label), ("up", &upload_label)],
                            ))
                            .id("metric-bandwidth")
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(ink()),
                        )
                        .child(self.render_overlaid_traffic_chart("spark", 36.0, false))
                        .child(
                            Label::new(
                                self.tf("download_peak", &[("peak", &format!("{peak_label:.1}"))]),
                            )
                            .id("metric-peak")
                            .text_xs()
                            .text_color(muted_ink()),
                        ),
                ),
            )
            .child(
                self.summary_card(
                    self.t("card_connection"),
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(self.metric_line(
                            "metric-online",
                            if self.latest_snapshot.is_some() {
                                good()
                            } else {
                                muted_ink()
                            },
                            if self.latest_snapshot.is_some() {
                                self.t("machine_online").to_string()
                            } else {
                                self.t("collecting_sample").to_string()
                            },
                            true,
                        ))
                        .child(
                            Label::new(self.tf(
                                "established_connections",
                                &[("count", &connection_count.to_string())],
                            ))
                            .id("metric-connections")
                            .text_xs()
                            .text_color(muted_ink()),
                        )
                        .child(
                            Label::new(self.machine_load_label())
                                .id("metric-load")
                                .text_xs()
                                .text_color(muted_ink()),
                        ),
                ),
            )
    }

    fn machine_load_label(&self) -> String {
        match &self.latest_snapshot {
            Some(snapshot) => {
                let memory_percent = if snapshot.total_memory_bytes > 0 {
                    snapshot.used_memory_bytes as f64 / snapshot.total_memory_bytes as f64 * 100.0
                } else {
                    0.0
                };
                self.tf(
                    "cpu_ram_line",
                    &[
                        ("cpu", &format!("{:.0}", snapshot.system_cpu_percent)),
                        ("ram", &format!("{:.0}", memory_percent)),
                    ],
                )
            }
            None => self.t("cpu_ram_unknown").to_string(),
        }
    }

    fn summary_card(&self, title: SharedString, body: impl IntoElement) -> impl IntoElement {
        with_card_surface(
            div()
                .id(SharedString::from(format!("summary-{title}")))
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(220.0))
                .min_h(px(118.0))
                .gap_2()
                .p_4(),
        )
        .child(
            Label::new(title.to_string())
                .id(SharedString::from(format!("summary-title-{title}")))
                .text_xs()
                .text_color(muted_ink()),
        )
        .child(body)
    }

    fn metric_line(
        &self,
        identity: &str,
        color: Hsla,
        text: String,
        emphasize: bool,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(7.0))
                    .h(px(7.0))
                    .rounded_full()
                    .bg(color)
                    .flex_none(),
            )
            .child(
                Label::new(text)
                    .id(SharedString::from(identity.to_string()))
                    .text_xs()
                    .text_color(color)
                    .when(emphasize, |label| {
                        label.text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    }),
            )
    }

    fn render_overlaid_traffic_chart(
        &self,
        identity: &str,
        height: f32,
        show_axes: bool,
    ) -> impl IntoElement {
        let download_chart = LineChart::new(self.bandwidth_history.clone())
            .id(SharedString::from(format!("{identity}-download")))
            .x(|sample: &BandwidthSample| sample.sample_index.to_string())
            .y(|sample: &BandwidthSample| sample.download_megabits_per_second)
            .stroke(gpui_kit::hsla(217.0 / 360.0, 0.85, 0.60, 1.0))
            .x_axis(show_axes)
            .grid(show_axes)
            .interactive(show_axes);
        let upload_chart = LineChart::new(self.bandwidth_history.clone())
            .id(SharedString::from(format!("{identity}-upload")))
            .x(|sample: &BandwidthSample| sample.sample_index.to_string())
            .y(|sample: &BandwidthSample| sample.upload_megabits_per_second)
            .stroke(gpui_kit::hsla(168.0 / 360.0, 0.62, 0.46, 1.0))
            .x_axis(false)
            .grid(false)
            .interactive(false);
        div()
            .relative()
            .w_full()
            .h(px(height))
            .child(div().absolute().inset_0().child(download_chart))
            .child(div().absolute().inset_0().child(upload_chart))
    }

    fn language_button(
        &self,
        cx: &mut Context<Self>,
        language: InterfaceLanguage,
        key: &'static str,
    ) -> impl IntoElement {
        let mut button = Button::new(SharedString::from(format!("language-{key}")))
            .small()
            .label(self.t(key))
            .on_click(cx.listener(move |this, _event, window, cx| {
                this.set_language(language, window, cx);
            }));
        if self.configuration.language == language {
            button = button.primary();
        }
        button
    }

    fn render_bulk_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_4()
            .h(px(40.0))
            .flex_none()
            .border_b_1()
            .border_color(hairline())
            .child(
                Label::new(self.tf(
                    "selected_count",
                    &[("count", &self.selection.len().to_string())],
                ))
                .text_sm(),
            )
            .child(
                Label::new(self.t("selection_hint"))
                    .text_xs()
                    .text_color(muted_ink()),
            )
            .child(
                Button::new("bulk-pause")
                    .xsmall()
                    .label(self.t("pause_selected"))
                    .on_click(cx.listener(|this, _event, window, cx| {
                        this.run_on_selection(window, cx, |state, key| state.pause(key));
                    })),
            )
            .child(
                Button::new("bulk-resume")
                    .xsmall()
                    .label(self.t("resume_selected"))
                    .on_click(cx.listener(|this, _event, window, cx| {
                        this.run_on_selection(window, cx, |state, key| state.resume(key));
                    })),
            )
            .child(
                Button::new("bulk-terminate")
                    .xsmall()
                    .label(self.t("terminate_selected"))
                    .on_click(cx.listener(|this, _event, window, cx| {
                        this.run_on_selection(window, cx, |state, key| state.terminate(key));
                    })),
            )
            .child(
                Button::new("bulk-kill")
                    .xsmall()
                    .danger()
                    .label(self.t("kill_selected"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        let keys = this.selection.keys.clone();
                        this.pending_dialog = Some(PendingDialog::ConfirmKillMany(keys));
                        cx.notify();
                    })),
            )
            .child(
                Button::new("bulk-clear")
                    .xsmall()
                    .ghost()
                    .label(self.t("clear_selection"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.selection.clear();
                        cx.notify();
                    })),
            )
    }

    fn render_table_header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let presented =
            presented_columns(&self.configuration.visible_columns, viewport_width(window));
        let compact_actions = viewport_width(window) < 1180.0;
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_4()
            .h(px(36.0))
            .border_b_1()
            .border_color(hairline())
            .bg(gpui_kit::hsla(220.0 / 360.0, 0.30, 0.98, 1.0));
        let visible_keys: Vec<u64> = self
            .visible_items()
            .iter()
            .map(|item| item.entry_key)
            .collect();
        let all_visible_selected = !visible_keys.is_empty()
            && visible_keys.iter().all(|key| self.selection.contains(*key));
        header = header.child(
            div()
                .id("select-visible-rows")
                .w(px(22.0))
                .flex_none()
                .cursor_pointer()
                .child(selection_mark(all_visible_selected))
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.toggle_visible_selection();
                    cx.notify();
                })),
        );
        for column in presented {
            let sort_column = match column {
                PresentedColumn::Regular(kind) => kind,
                PresentedColumn::CpuAndMemory => ColumnKind::CpuUsage,
            };
            let is_sorted = self.configuration.sort_column == sort_column
                || (column == PresentedColumn::CpuAndMemory
                    && self.configuration.sort_column == ColumnKind::MemoryUsage);
            let arrow = if is_sorted {
                if self.configuration.sort_is_ascending {
                    " ↑"
                } else {
                    " ↓"
                }
            } else {
                ""
            };
            let label_text = match column {
                PresentedColumn::CpuAndMemory => format!("{}{arrow}", self.t("col_cpu_ram")),
                PresentedColumn::Regular(kind) => format!("{}{arrow}", self.column_phrase(kind)),
            };
            let header_id = match column {
                PresentedColumn::CpuAndMemory => "sort-header-cpu-ram".to_string(),
                PresentedColumn::Regular(kind) => format!("sort-header-{kind:?}"),
            };
            let label_id = format!("sort-label-{header_id}");
            let mut cell = div()
                .id(SharedString::from(header_id))
                .cursor_pointer()
                .child(
                    Label::new(label_text)
                        .id(SharedString::from(label_id))
                        .text_xs()
                        .text_color(muted_ink()),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    this.handle_sort_click(sort_column, cx);
                }));
            cell = if matches!(column, PresentedColumn::Regular(ColumnKind::Process)) {
                cell.flex_1().min_w(px(180.0))
            } else {
                cell.w(px(presented_column_width(column))).flex_none()
            };
            header = header.child(cell);
        }
        header.child(
            div()
                .w(px(action_column_width(compact_actions)))
                .flex_none()
                .child(
                    Label::new(self.t("actions"))
                        .text_xs()
                        .text_color(muted_ink()),
                ),
        )
    }

    fn render_actions_cell(
        &self,
        cx: &mut Context<Self>,
        item: &ProcessListItem,
        compact_actions: bool,
    ) -> impl IntoElement {
        let entry_key = item.entry_key;
        let is_stopped = item.managed_status == ManagedProcessStatus::Stopped;
        let is_paused = item.managed_status == ManagedProcessStatus::Paused;
        let is_running = item.managed_status == ManagedProcessStatus::Running;
        let mut actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .w(px(action_column_width(compact_actions)))
            .flex_none()
            .child(
                Switch::new(SharedString::from(format!("run-toggle-{entry_key}")))
                    .xsmall()
                    .color(good())
                    .checked(is_running)
                    .tooltip(if is_running {
                        self.t("row_pause_tooltip")
                    } else if is_paused {
                        self.t("row_resume_tooltip")
                    } else {
                        self.t("row_restart_tooltip")
                    })
                    .on_change(cx.listener(move |this, checked, window, cx| {
                        let result = if *checked {
                            if is_stopped {
                                this.processes_state
                                    .restart(entry_key, None, &this.interface)
                            } else {
                                this.processes_state.resume(entry_key)
                            }
                        } else if !is_stopped {
                            this.processes_state.pause(entry_key)
                        } else {
                            Ok(String::new())
                        };
                        if !result.as_ref().is_ok_and(|message| message.is_empty()) {
                            this.run_result(window, cx, result);
                        }
                    })),
            );

        if !is_stopped {
            actions = actions.child(
                Button::new(SharedString::from(format!("terminate-{entry_key}")))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Square)
                    .tooltip(self.t("terminate_tooltip"))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        let result = this.processes_state.terminate(entry_key);
                        this.run_result(window, cx, result);
                    })),
            );
            actions = actions.child(
                Button::new(SharedString::from(format!("kill-{entry_key}")))
                    .xsmall()
                    .ghost()
                    .danger()
                    .icon(IconName::Delete)
                    .tooltip(self.t("kill_tooltip"))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.pending_dialog = Some(PendingDialog::ConfirmKill(entry_key));
                        cx.notify();
                    })),
            );
        } else {
            actions = actions.child(
                Button::new(SharedString::from(format!("remove-{entry_key}")))
                    .xsmall()
                    .ghost()
                    .danger()
                    .icon(IconName::Delete)
                    .tooltip(self.t("remove_tooltip"))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        let result = this.processes_state.remove_from_list(entry_key);
                        this.run_result(window, cx, result);
                    })),
            );
        }

        if !compact_actions {
            actions = actions.child(
                Button::new(SharedString::from(format!("change-port-{entry_key}")))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Replace)
                    .tooltip(self.t("change_port_tooltip"))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.open_change_port_dialog(entry_key, window, cx);
                    })),
            );
        }
        actions = actions.child(
            Button::new(SharedString::from(format!("details-{entry_key}")))
                .xsmall()
                .ghost()
                .icon(IconName::Info)
                .tooltip(self.t("details_tooltip"))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    this.selection.focus(entry_key);
                    this.pending_dialog = Some(PendingDialog::ProcessDetails(entry_key));
                    cx.notify();
                })),
        );
        if !compact_actions {
            actions = actions.child(
                Button::new(SharedString::from(format!("open-url-{entry_key}")))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Globe)
                    .tooltip(self.t("open_browser_tooltip"))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        let port = this
                            .processes_state
                            .get_process(entry_key)
                            .and_then(|entry| entry.record.primary_port());
                        match port {
                            Some(port) => {
                                let url = format!("http://127.0.0.1:{port}");
                                let opened = open_url_in_browser(&url);
                                let result = if opened {
                                    Ok(coded("opening_url", &[("url", &url)]))
                                } else {
                                    Err(coded("open_url_failed", &[("url", &url)]))
                                };
                                this.run_result(window, cx, result);
                            }
                            None => {
                                this.run_result(window, cx, Err(coded("no_known_port", &[])));
                            }
                        }
                    })),
            );
        }
        actions
    }

    fn render_process_row(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        item: ProcessListItem,
    ) -> impl IntoElement {
        let entry_key = item.entry_key;
        let is_selected = self.selection.contains(entry_key);
        let record = &item.record;
        let now_seconds = current_unix_seconds();
        let running_time = if record.start_time_unix_seconds > 0
            && now_seconds >= record.start_time_unix_seconds
        {
            format_duration(now_seconds - record.start_time_unix_seconds)
        } else {
            "—".to_string()
        };
        let (badge_background, badge_foreground) = status_badge_colors(item.managed_status);
        let memory_label = {
            let percent = self
                .latest_snapshot
                .as_ref()
                .filter(|snapshot| snapshot.total_memory_bytes > 0)
                .map(|snapshot| {
                    record.memory_bytes as f64 / snapshot.total_memory_bytes as f64 * 100.0
                })
                .unwrap_or(0.0);
            if percent > 0.0 {
                format!("{} ({:.1}%)", format_bytes(record.memory_bytes), percent)
            } else {
                format_bytes(record.memory_bytes)
            }
        };

        let mut row = div()
            .id(SharedString::from(format!("process-row-{entry_key}")))
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_4()
            .h(px(52.0))
            .border_b_1()
            .border_color(hairline())
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, _window, cx| {
                    let modifiers = event.modifiers();
                    this.select_entry(
                        entry_key,
                        modifiers.shift,
                        modifiers.control || modifiers.platform,
                    );
                    cx.notify();
                }),
            );
        row = row.child(selection_mark(is_selected));

        let presented =
            presented_columns(&self.configuration.visible_columns, viewport_width(window));
        for column in presented {
            let cell: gpui_kit::AnyElement = match column {
                PresentedColumn::CpuAndMemory => div()
                    .w(px(presented_column_width(PresentedColumn::CpuAndMemory)))
                    .flex_none()
                    .child(
                        Label::new(format!(
                            "{:.1}% / {}",
                            record.cpu_percent,
                            format_bytes(record.memory_bytes)
                        ))
                        .text_sm()
                        .text_color(ink()),
                    )
                    .into_any_element(),
                PresentedColumn::Regular(column) => match column {
                    ColumnKind::Process => div()
                        .flex_1()
                        .min_w(px(180.0))
                        .flex()
                        .flex_col()
                        .child(
                            Label::new(self.display_name(&item))
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(ink()),
                        )
                        .child(
                            Label::new(self.tf(
                                "pid_line",
                                &[("pid", &record.process_identifier.to_string())],
                            ))
                            .text_xs()
                            .text_color(muted_ink()),
                        )
                        .into_any_element(),
                    ColumnKind::LocalPort => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(
                            Label::new(listening_port_labels(
                                record,
                                self.interface.phrase("stopped_port_suffix"),
                            ))
                            .text_sm(),
                        )
                        .into_any_element(),
                    ColumnKind::Protocol => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(Label::new(unique_protocols(&record.ports)).text_sm())
                        .into_any_element(),
                    ColumnKind::Address => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(Label::new(unique_addresses(&record.ports)).text_sm())
                        .into_any_element(),
                    ColumnKind::CpuUsage => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(Label::new(format!("{:.1}%", record.cpu_percent)).text_sm())
                        .into_any_element(),
                    ColumnKind::MemoryUsage => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(Label::new(memory_label.clone()).text_sm())
                        .into_any_element(),
                    ColumnKind::ThreadCount => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(
                            Label::new(
                                record
                                    .thread_count
                                    .map(|count| count.to_string())
                                    .unwrap_or_else(|| "—".to_string()),
                            )
                            .text_sm(),
                        )
                        .into_any_element(),
                    ColumnKind::ConnectionCount => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(
                            Label::new(
                                record
                                    .connection_count
                                    .map(|count| count.to_string())
                                    .unwrap_or_else(|| "—".to_string()),
                            )
                            .text_sm(),
                        )
                        .into_any_element(),
                    ColumnKind::RunningTime => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(Label::new(running_time.clone()).text_sm())
                        .into_any_element(),
                    ColumnKind::Status => div()
                        .w(px(column_width(column)))
                        .flex_none()
                        .child(
                            div()
                                .px_2()
                                .py_0()
                                .rounded_full()
                                .bg(badge_background)
                                .child(
                                    Label::new(self.status_phrase(item.managed_status))
                                        .text_xs()
                                        .text_color(badge_foreground),
                                ),
                        )
                        .into_any_element(),
                },
            };
            row = row.child(cell);
        }
        row = row.child(self.render_actions_cell(cx, &item, viewport_width(window) < 1180.0));
        if is_selected {
            row = row.bg(accent_soft());
        }
        row
    }

    fn render_process_table(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.visible_items();
        let mut table_column = with_card_surface(
            div().flex().flex_col().flex_1().min_h_0().overflow_hidden(),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_4()
                .h(px(44.0))
                .flex_none()
                .child(
                    Label::new(self.t("processes_title"))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(ink()),
                )
                .child(
                    Label::new(self.tf("visible_count", &[("count", &visible.len().to_string())]))
                        .text_xs()
                        .text_color(muted_ink()),
                ),
        );
        if self.selection.len() > 1 {
            table_column = table_column.child(self.render_bulk_bar(cx));
        }

        if !self.has_completed_first_snapshot {
            table_column = table_column.child(
                div()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(Label::new(self.t("collecting_processes"))),
            );
        } else if visible.is_empty() {
            table_column = table_column.child(
                div()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .p_4()
                    .child(
                        Label::new(self.t("empty_processes"))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                    )
                    .child(
                        Label::new(self.t("empty_processes_hint"))
                            .text_sm()
                            .text_color(muted_ink()),
                    ),
            );
        } else {
            let mut scrollable_rows = div()
                .id("process-table-scroll")
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .overflow_x_scroll()
                .child(self.render_table_header(window, cx));
            for item in visible {
                scrollable_rows = scrollable_rows.child(self.render_process_row(window, cx, item));
            }
            table_column = table_column.child(scrollable_rows);
        }
        table_column
    }

    fn render_bandwidth_charts(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .min_h_0()
            .child(
                Label::new(self.t("traffic_title"))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(ink()),
            )
            .child(
                Label::new(self.t("traffic_legend"))
                    .text_xs()
                    .text_color(muted_ink()),
            )
            .child(self.render_overlaid_traffic_chart("bandwidth", 112.0, false))
    }

    fn render_activity_panel(
        &self,
        cx: &mut Context<Self>,
        maximum_entries: usize,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut entries_column = div()
            .id("activity-scroll")
            .flex_col()
            .gap_2()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let total_entries = self.processes_state.activity_log.len();
        let start_index = total_entries.saturating_sub(maximum_entries);
        for (entry_offset, entry) in self
            .processes_state
            .activity_log
            .iter()
            .skip(start_index)
            .enumerate()
        {
            let entry_position = start_index + entry_offset;
            entries_column = entries_column.child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        Label::new(format!("[{}]", format_clock_time(entry.unix_seconds)))
                            .id(SharedString::from(format!(
                                "activity-time-{entry_position}"
                            )))
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        Label::new(self.interface.present(&entry.message))
                            .id(SharedString::from(format!(
                                "activity-message-{entry_position}"
                            )))
                            .text_xs(),
                    ),
            );
        }
        if self.processes_state.activity_log.is_empty() {
            entries_column = entries_column.child(
                Label::new(self.t("activity_empty"))
                    .text_xs()
                    .text_color(theme.muted_foreground),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .min_h_0()
            .child(
                Label::new(self.t("activity_title"))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(ink()),
            )
            .child(entries_column)
    }

    fn render_dashboard_page(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stack_bottom = viewport_width(window) < 1080.0;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(self.render_cards_row(cx))
            .child(self.render_process_table(window, cx))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .flex_none()
                    .when(stack_bottom, |panels| panels.flex_col())
                    .when(!stack_bottom, |panels| panels.flex_row().h(px(196.0)))
                    .child(
                        with_card_surface(div().flex_1().min_h(px(168.0)).min_w_0().p_4())
                            .child(self.render_bandwidth_charts(cx)),
                    )
                    .child(
                        with_card_surface(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h(px(168.0))
                                .min_w_0()
                                .p_4(),
                        )
                        .child(self.render_activity_panel(cx, 6)),
                    ),
            )
    }

    fn render_traffic_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (download_label, upload_label) = match &self.latest_snapshot {
            Some(snapshot) => (
                format_transfer_rate(snapshot.network.download_bytes_per_second),
                format_transfer_rate(snapshot.network.upload_bytes_per_second),
            ),
            None => ("—".to_string(), "—".to_string()),
        };
        let peak_download = self
            .bandwidth_history
            .iter()
            .map(|sample| sample.download_megabits_per_second)
            .fold(0.0f64, f64::max);
        let peak_upload = self
            .bandwidth_history
            .iter()
            .map(|sample| sample.upload_megabits_per_second)
            .fold(0.0f64, f64::max);
        let (session_received_label, session_transmitted_label) = match (
            &self.latest_snapshot,
            self.session_received_bytes_at_start,
            self.session_transmitted_bytes_at_start,
        ) {
            (Some(snapshot), Some(start_received), Some(start_transmitted)) => (
                format_bytes(
                    snapshot
                        .network
                        .total_received_bytes
                        .saturating_sub(start_received),
                ),
                format_bytes(
                    snapshot
                        .network
                        .total_transmitted_bytes
                        .saturating_sub(start_transmitted),
                ),
            ),
            _ => ("—".to_string(), "—".to_string()),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                Label::new(self.t("sidebar_traffic"))
                    .text_xl()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(self.render_stat_card(
                        cx,
                        self.t("download_now"),
                        download_label,
                        vec![self.tf("peak_line", &[("value", &format!("{peak_download:.1}"))])],
                    ))
                    .child(self.render_stat_card(
                        cx,
                        self.t("upload_now"),
                        upload_label,
                        vec![self.tf("peak_line", &[("value", &format!("{peak_upload:.1}"))])],
                    ))
                    .child(self.render_stat_card(
                        cx,
                        self.t("received_session"),
                        session_received_label,
                        vec![self.t("since_open").to_string()],
                    ))
                    .child(self.render_stat_card(
                        cx,
                        self.t("sent_session"),
                        session_transmitted_label,
                        vec![self.t("since_open").to_string()],
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .child(self.render_bandwidth_charts(cx)),
            )
            .child(
                Label::new(self.t("traffic_note"))
                    .text_xs()
                    .text_color(theme.muted_foreground),
            )
    }

    fn render_logs_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                Label::new(self.t("sidebar_logs"))
                    .text_xl()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .child(self.render_activity_panel(cx, 300)),
                    )
                    .child(self.render_selected_output_panel(cx)),
            )
    }

    fn render_selected_output_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(420.0))
            .flex_none()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(theme.border);
        panel = panel.child(
            Label::new(self.t("selected_output")).font_weight(gpui_kit::FontWeight::SEMIBOLD),
        );
        match self
            .selection
            .focused()
            .and_then(|entry_key| self.processes_state.get_process(entry_key))
        {
            Some(entry) => {
                panel = panel.child(
                    Label::new(
                        self.tf(
                            "pid_name",
                            &[
                                (
                                    "name",
                                    &self
                                        .processes_state
                                        .list_item_for(entry.entry_key)
                                        .map(|item| self.display_name(&item))
                                        .unwrap_or_else(|| self.t("process_fallback").to_string()),
                                ),
                                ("pid", &entry.record.process_identifier.to_string()),
                            ],
                        ),
                    )
                    .text_sm(),
                );
                match &entry.output_log_path {
                    Some(log_path) => {
                        let lines = read_tail_lines(log_path, 60);
                        let mut lines_column = div()
                            .id("selected-output-scroll")
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll();
                        if lines.is_empty() {
                            lines_column = lines_column.child(
                                Label::new(self.t("output_empty"))
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            );
                        }
                        for (line_index, line) in lines.into_iter().enumerate() {
                            lines_column = lines_column.child(
                                Label::new(line)
                                    .id(SharedString::from(format!("selected-output-{line_index}")))
                                    .text_xs(),
                            );
                        }
                        panel = panel.child(lines_column);
                    }
                    None => {
                        panel = panel.child(
                            Label::new(self.t("output_not_captured"))
                                .text_sm()
                                .text_color(theme.muted_foreground),
                        );
                    }
                }
            }
            None => {
                panel = panel.child(
                    Label::new(self.t("select_process_for_output"))
                        .text_sm()
                        .text_color(theme.muted_foreground),
                );
            }
        }
        panel
    }

    fn render_configuration_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut columns_column = div().flex().flex_col().gap_1();
        for column in ColumnKind::all_columns() {
            let is_visible = self.configuration.visible_columns.contains(&column);
            let column_for_handler = column;
            columns_column = columns_column.child(
                Checkbox::new(SharedString::from(format!("column-{column:?}")))
                    .label(self.column_phrase(column))
                    .checked(is_visible)
                    .on_change(cx.listener(move |this, checked, _window, cx| {
                        this.configuration
                            .set_column_visible(column_for_handler, *checked);
                        this.persist_configuration();
                        cx.notify();
                    })),
            );
        }

        let mut interval_buttons = div().flex().flex_row().gap_2();
        for interval_seconds in [1u64, 2, 5, 10] {
            let is_selected = self.configuration.refresh_interval_seconds == interval_seconds;
            let mut button =
                Button::new(SharedString::from(format!("interval-{interval_seconds}")))
                    .label(format!("{interval_seconds}s"))
                    .small()
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.configuration.refresh_interval_seconds = interval_seconds;
                        this.persist_configuration();
                        cx.notify();
                    }));
            if is_selected {
                button = button.primary();
            }
            interval_buttons = interval_buttons.child(button);
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                Label::new(self.t("sidebar_settings"))
                    .text_xl()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(Label::new(self.t("language")))
                    .child(self.language_button(cx, InterfaceLanguage::Portuguese, "language_pt"))
                    .child(self.language_button(cx, InterfaceLanguage::English, "language_en"))
                    .child(self.language_button(cx, InterfaceLanguage::Spanish, "language_es"))
                    .child(self.language_button(cx, InterfaceLanguage::Japanese, "language_ja")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                Label::new(self.t("columns"))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                            )
                            .child(columns_column),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                Label::new(self.t("default_behavior"))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                            )
                            .child(
                                Switch::new("config-only-web")
                                    .label(self.t("filter_web_default"))
                                    .checked(self.configuration.show_only_web_processes)
                                    .on_change(cx.listener(|this, checked, _window, cx| {
                                        this.configuration.show_only_web_processes = *checked;
                                        this.persist_configuration();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Switch::new("config-show-stopped")
                                    .label(self.t("keep_stopped_visible"))
                                    .checked(self.configuration.show_stopped_processes)
                                    .on_change(cx.listener(|this, checked, _window, cx| {
                                        this.configuration.show_stopped_processes = *checked;
                                        this.persist_configuration();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Switch::new("config-show-without-ports")
                                    .label(self.t("show_without_ports_tooltip"))
                                    .checked(self.configuration.show_processes_without_ports)
                                    .on_change(cx.listener(|this, checked, _window, cx| {
                                        this.configuration.show_processes_without_ports = *checked;
                                        this.persist_configuration();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Label::new(self.t("auto_refresh"))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                            )
                            .child(interval_buttons)
                            .child(
                                Label::new(self.tf(
                                    "sort_current",
                                    &[
                                        (
                                            "column",
                                            &self.column_phrase(self.configuration.sort_column),
                                        ),
                                        (
                                            "direction",
                                            self.interface.phrase(
                                                if self.configuration.sort_is_ascending {
                                                    "sort_ascending"
                                                } else {
                                                    "sort_descending"
                                                },
                                            ),
                                        ),
                                    ],
                                ))
                                .text_sm()
                                .text_color(theme.muted_foreground),
                            )
                            .child(
                                Label::new(
                                    self.tf(
                                        "nicknames_saved",
                                        &[(
                                            "count",
                                            &self
                                                .configuration
                                                .custom_process_nicknames
                                                .len()
                                                .to_string(),
                                        )],
                                    ),
                                )
                                .text_xs()
                                .text_color(theme.muted_foreground),
                            )
                            .child(
                                Button::new("reset-configuration")
                                    .small()
                                    .label(self.t("restore_defaults"))
                                    .on_click(cx.listener(|this, _event, window, cx| {
                                        this.configuration = AppConfiguration::default();
                                        this.persist_configuration();
                                        this.run_result(
                                            window,
                                            cx,
                                            Ok(coded("settings_restored", &[])),
                                        );
                                    })),
                            ),
                    ),
            )
            .child(
                Label::new(self.t("settings_saved_path"))
                    .text_xs()
                    .text_color(theme.muted_foreground),
            )
    }

    fn render_dialog_shell(
        &self,
        cx: &mut Context<Self>,
        title: SharedString,
        content: gpui_kit::AnyElement,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::hsla(0.0, 0.0, 0.0, 0.45))
            .child(
                div()
                    .id("dialog-panel")
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w(px(580.0))
                    .max_h(px(660.0))
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                Label::new(title.to_string())
                                    .text_base()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("dialog-close")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Close)
                                    .tooltip(self.t("close"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.pending_dialog = None;
                                        this.dialog_port_input = None;
                                        this.spawn_command_input = None;
                                        this.spawn_directory_input = None;
                                        this.spawn_port_input = None;
                                        this.nickname_input = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(content),
            )
    }

    fn detail_row(
        &self,
        cx: &mut Context<Self>,
        label: SharedString,
        value: String,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .flex()
            .flex_row()
            .gap_3()
            .child(
                div().w(px(165.0)).flex_none().child(
                    Label::new(label.to_string())
                        .id(SharedString::from(format!("detail-label-{label}")))
                        .text_sm()
                        .text_color(theme.muted_foreground),
                ),
            )
            .child(
                div().flex_1().child(
                    Label::new(value)
                        .id(SharedString::from(format!("detail-value-{label}")))
                        .text_sm(),
                ),
            )
    }

    fn render_details_dialog(&self, cx: &mut Context<Self>, entry_key: u64) -> impl IntoElement {
        let Some(entry) = self.processes_state.get_process(entry_key) else {
            return self.render_dialog_shell(
                cx,
                self.t("details_title"),
                div()
                    .child(Label::new(self.t("not_in_list")))
                    .into_any_element(),
            );
        };
        let record = entry.record.clone();
        let now_seconds = current_unix_seconds();
        let running_time = if record.start_time_unix_seconds > 0
            && now_seconds >= record.start_time_unix_seconds
        {
            format_duration(now_seconds - record.start_time_unix_seconds)
        } else {
            "—".to_string()
        };
        let ports_text = if record.ports.is_empty() {
            self.t("no_listening").to_string()
        } else {
            record
                .ports
                .iter()
                .map(|binding| {
                    format!(
                        "{}://{}:{}",
                        binding.protocol.label().to_lowercase(),
                        binding.address,
                        binding.port
                    )
                })
                .collect::<Vec<String>>()
                .join(", ")
        };
        let execution_state_label = match record.execution_state {
            ExecutionState::Running => self.t("exec_running"),
            ExecutionState::Sleeping => self.t("exec_sleeping"),
            ExecutionState::Idle => self.t("exec_idle"),
            ExecutionState::DiskSleep => self.t("exec_disk_sleep"),
            ExecutionState::Stopped => self.t("exec_stopped"),
            ExecutionState::Zombie => self.t("exec_zombie"),
            ExecutionState::Dead => self.t("exec_dead"),
            ExecutionState::Unknown => self.t("exec_unknown"),
        };
        let mut content = div().flex().flex_col().gap_2();
        content = content
            .child(
                self.detail_row(
                    cx,
                    self.t("detail_name"),
                    self.processes_state
                        .list_item_for(entry_key)
                        .map(|item| self.display_name(&item))
                        .unwrap_or_else(|| self.t("process_fallback").to_string()),
                ),
            )
            .child(self.detail_row(
                cx,
                self.t("detail_nickname"),
                match (
                    self.processes_state.custom_nickname_for(entry_key),
                    &record.project_nickname,
                    &record.project_nickname_source,
                ) {
                    (Some(custom), _, _) => self.tf("nickname_custom", &[("name", &custom)]),
                    (None, Some(detected), Some(source)) => self.tf(
                        "nickname_detected",
                        &[
                            ("name", detected),
                            ("source", &self.nickname_source_phrase(source)),
                        ],
                    ),
                    (None, Some(detected), None) => detected.clone(),
                    (None, None, _) => "—".to_string(),
                },
            ))
            .child(self.detail_row(
                cx,
                self.t("detail_kind"),
                match crate::core::process_kind::framework_detail_from_command_arguments(
                    &record.command_arguments,
                ) {
                    Some(framework) => {
                        format!("{} ({framework})", self.kind_phrase(record.kind))
                    }
                    None => self.kind_phrase(record.kind),
                },
            ))
            .child(self.detail_row(
                cx,
                self.t("detail_app_status"),
                self.status_phrase(entry.managed_status),
            ))
            .child(self.detail_row(
                cx,
                self.t("detail_system_state"),
                execution_state_label.to_string(),
            ))
            .child(self.detail_row(
                cx,
                self.t("detail_pid"),
                record.process_identifier.to_string(),
            ))
            .child(
                self.detail_row(
                    cx,
                    self.t("detail_parent_pid"),
                    record
                        .parent_process_identifier
                        .map(|pid| pid.to_string())
                        .unwrap_or_else(|| "—".to_string()),
                ),
            )
            .child(self.detail_row(
                cx,
                self.t("detail_executable"),
                record.executable_path.clone(),
            ))
            .child(self.detail_row(cx, self.t("detail_command"), record.command_line()))
            .child(self.detail_row(
                cx,
                self.t("detail_workdir"),
                record.working_directory.clone(),
            ))
            .child(self.detail_row(cx, self.t("detail_ports"), ports_text))
            .child(self.detail_row(cx, self.t("col_cpu"), format!("{:.2}%", record.cpu_percent)))
            .child(self.detail_row(cx, self.t("col_memory"), format_bytes(record.memory_bytes)))
            .child(
                self.detail_row(
                    cx,
                    self.t("col_threads"),
                    record
                        .thread_count
                        .map(|count| count.to_string())
                        .unwrap_or_else(|| "—".to_string()),
                ),
            )
            .child(
                self.detail_row(
                    cx,
                    self.t("detail_open_files"),
                    record
                        .open_file_count
                        .map(|count| count.to_string())
                        .unwrap_or_else(|| "—".to_string()),
                ),
            )
            .child(
                self.detail_row(
                    cx,
                    self.t("detail_tcp_connections"),
                    record
                        .connection_count
                        .map(|count| count.to_string())
                        .unwrap_or_else(|| "—".to_string()),
                ),
            )
            .child(self.detail_row(cx, self.t("detail_user"), record.user_name.clone()))
            .child(self.detail_row(
                cx,
                self.t("detail_started"),
                if record.start_time_unix_seconds > 0 {
                    format_date_time(record.start_time_unix_seconds)
                } else {
                    "—".to_string()
                },
            ))
            .child(self.detail_row(cx, self.t("col_running_time"), running_time))
            .child(
                self.detail_row(
                    cx,
                    self.t("detail_capture"),
                    if entry.was_spawned_by_this_application {
                        self.t("capture_yes")
                    } else {
                        self.t("capture_no")
                    }
                    .to_string(),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .pt_2()
                    .child(
                        Button::new("details-close-button")
                            .small()
                            .label(self.t("close"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.pending_dialog = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("details-nickname-button")
                            .small()
                            .label(self.t("set_nickname"))
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                this.open_change_nickname_dialog(entry_key, window, cx);
                            })),
                    )
                    .child(
                        Button::new("details-output-button")
                            .small()
                            .label(self.t("view_output"))
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                this.pending_dialog = Some(PendingDialog::ProcessOutput(entry_key));
                                cx.notify();
                            })),
                    ),
            );
        self.render_dialog_shell(
            cx,
            self.t("details_dialog_title"),
            content.into_any_element(),
        )
    }

    fn render_kill_confirm_dialog(
        &self,
        cx: &mut Context<Self>,
        entry_key: u64,
    ) -> impl IntoElement {
        let entry_name = self
            .processes_state
            .get_process(entry_key)
            .map(|entry| {
                self.tf(
                    "pid_name",
                    &[
                        (
                            "name",
                            &self
                                .processes_state
                                .list_item_for(entry_key)
                                .map(|item| self.display_name(&item))
                                .unwrap_or_else(|| self.t("process_fallback").to_string()),
                        ),
                        ("pid", &entry.record.process_identifier.to_string()),
                    ],
                )
            })
            .unwrap_or_else(|| self.t("selected_process").to_string());
        let content = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Label::new(self.tf("confirm_kill_body", &[("name", &entry_name)])).text_sm())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("kill-cancel")
                            .small()
                            .label(self.t("cancel"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.pending_dialog = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("kill-confirm")
                            .small()
                            .danger()
                            .label(self.t("kill_process"))
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                this.pending_dialog = None;
                                let result = this.processes_state.kill(entry_key);
                                this.prune_selection();
                                this.run_result(window, cx, result);
                            })),
                    ),
            );
        self.render_dialog_shell(cx, self.t("confirm_kill_title"), content.into_any_element())
    }

    fn render_kill_many_dialog(&self, cx: &mut Context<Self>, keys: Vec<u64>) -> impl IntoElement {
        let content = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Label::new(self.tf(
                    "confirm_kill_many_body",
                    &[("count", &keys.len().to_string())],
                ))
                .text_sm(),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("kill-many-cancel")
                            .small()
                            .label(self.t("cancel"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.pending_dialog = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("kill-many-confirm")
                            .small()
                            .danger()
                            .label(self.t("kill_selected_confirm"))
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                this.pending_dialog = None;
                                this.selection.keys = keys.clone();
                                this.run_on_selection(window, cx, |state, key| state.kill(key));
                            })),
                    ),
            );
        self.render_dialog_shell(
            cx,
            self.t("confirm_kill_many_title"),
            content.into_any_element(),
        )
    }

    fn render_change_port_dialog(
        &self,
        cx: &mut Context<Self>,
        entry_key: u64,
    ) -> impl IntoElement {
        let Some(input_entity) = self.dialog_port_input.clone() else {
            return self.render_dialog_shell(
                cx,
                self.t("change_port_title"),
                div()
                    .child(Label::new(self.t("input_unavailable")))
                    .into_any_element(),
            );
        };
        let (current_port_text, strategy_hint) = match self.processes_state.get_process(entry_key) {
            Some(entry) => {
                let current = entry
                    .record
                    .primary_port()
                    .map(|port| port.to_string())
                    .unwrap_or_else(|| "—".to_string());
                let preview_record = entry.record.clone();
                let hint = build_restart_spec(&preview_record, Some(65534), &self.interface)
                    .port_strategy_description
                    .replace("65534", self.interface.phrase("new_port_word"));
                (current, hint)
            }
            None => ("—".to_string(), String::new()),
        };
        let hint_without_zero = strategy_hint;
        let content = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Label::new(self.tf(
                    "change_port_explain",
                    &[("port", &current_port_text), ("hint", &hint_without_zero)],
                ))
                .text_sm(),
            )
            .child(Input::new(&input_entity))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("change-port-cancel")
                            .small()
                            .label(self.t("cancel"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.pending_dialog = None;
                                this.dialog_port_input = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("change-port-confirm")
                            .small()
                            .primary()
                            .label(self.t("restart_on_port"))
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                this.confirm_change_port(entry_key, window, cx);
                            })),
                    ),
            );
        self.render_dialog_shell(
            cx,
            self.t("change_port_dialog_title"),
            content.into_any_element(),
        )
    }

    fn render_output_dialog(&self, cx: &mut Context<Self>, entry_key: u64) -> impl IntoElement {
        let (title_name, lines) = match self.processes_state.get_process(entry_key) {
            Some(entry) => {
                let name = self
                    .processes_state
                    .list_item_for(entry_key)
                    .map(|item| self.display_name(&item))
                    .unwrap_or_else(|| self.t("process_fallback").to_string());
                let lines = match &entry.output_log_path {
                    Some(path) => read_tail_lines(path, 120),
                    None => Vec::new(),
                };
                (name, lines)
            }
            None => (self.t("process_fallback").to_string(), Vec::new()),
        };
        let mut lines_column = div()
            .id("output-dialog-scroll")
            .flex_col()
            .gap_1()
            .max_h(px(420.0))
            .overflow_y_scroll();
        if lines.is_empty() {
            lines_column = lines_column.child(Label::new(self.t("no_output_yet")).text_sm());
        }
        for (line_index, line) in lines.into_iter().enumerate() {
            lines_column = lines_column.child(
                Label::new(line)
                    .id(SharedString::from(format!("output-line-{line_index}")))
                    .text_xs(),
            );
        }
        let content = div().flex().flex_col().gap_3().child(lines_column).child(
            div().flex().flex_row().justify_end().child(
                Button::new("output-close")
                    .small()
                    .label(self.t("close"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.pending_dialog = None;
                        cx.notify();
                    })),
            ),
        );
        self.render_dialog_shell(
            cx,
            self.tf("output_dialog_title", &[("name", &title_name)])
                .into(),
            content.into_any_element(),
        )
    }

    fn render_new_process_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(command_input), Some(directory_input), Some(port_input)) = (
            self.spawn_command_input.clone(),
            self.spawn_directory_input.clone(),
            self.spawn_port_input.clone(),
        ) else {
            return self.render_dialog_shell(
                cx,
                self.t("new_process"),
                div()
                    .child(Label::new(self.t("input_unavailable")))
                    .into_any_element(),
            );
        };
        let content = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Label::new(self.t("command_label"))
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            )
            .child(Input::new(&command_input))
            .child(
                Label::new(self.t("detail_workdir"))
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            )
            .child(Input::new(&directory_input))
            .child(
                Label::new(self.t("port_label"))
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD),
            )
            .child(Input::new(&port_input))
            .child(Label::new(self.t("spawn_hint")).text_xs())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .justify_end()
                    .pt_2()
                    .child(
                        Button::new("new-process-cancel")
                            .small()
                            .label(self.t("cancel"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.pending_dialog = None;
                                this.spawn_command_input = None;
                                this.spawn_directory_input = None;
                                this.spawn_port_input = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-process-confirm")
                            .small()
                            .primary()
                            .label(self.t("start_process"))
                            .on_click(cx.listener(|this, _event, window, cx| {
                                this.confirm_new_process(window, cx);
                            })),
                    ),
            );
        self.render_dialog_shell(cx, self.t("new_process"), content.into_any_element())
    }

    fn open_change_nickname_dialog(
        &mut self,
        entry_key: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let default_value = self
            .processes_state
            .custom_nickname_for(entry_key)
            .or_else(|| {
                self.processes_state
                    .get_process(entry_key)
                    .and_then(|entry| entry.record.project_nickname.clone())
            })
            .unwrap_or_default();
        self.nickname_input = Some(cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.t("nickname_placeholder"))
                .default_value(default_value)
        }));
        self.pending_dialog = Some(PendingDialog::ChangeNickname(entry_key));
        cx.notify();
    }

    fn confirm_change_nickname(
        &mut self,
        entry_key: u64,
        clear_custom_nickname: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.processes_state.get_process(entry_key) else {
            return;
        };
        let key = nickname_key(
            &entry.record.working_directory,
            &entry.record.command_line(),
        );
        let entered_nickname = if clear_custom_nickname {
            String::new()
        } else {
            self.nickname_input
                .clone()
                .map(|input_entity| input_entity.read(cx).value().to_string())
                .unwrap_or_default()
        };
        let trimmed_nickname = entered_nickname.trim().to_string();
        self.configuration
            .custom_process_nicknames
            .retain(|existing| existing.key != key);
        if !trimmed_nickname.is_empty() {
            self.configuration
                .custom_process_nicknames
                .push(CustomProcessNickname {
                    key,
                    nickname: trimmed_nickname.clone(),
                });
        }
        self.persist_configuration();
        self.processes_state
            .set_custom_nicknames(&self.configuration.custom_process_nicknames);
        self.pending_dialog = None;
        self.nickname_input = None;
        let message = if trimmed_nickname.is_empty() {
            self.t("nickname_removed").to_string()
        } else {
            coded("nickname_saved", &[("name", &trimmed_nickname)])
        };
        self.run_result(window, cx, Ok(message));
    }

    fn render_change_nickname_dialog(
        &self,
        cx: &mut Context<Self>,
        entry_key: u64,
    ) -> impl IntoElement {
        let Some(input_entity) = self.nickname_input.clone() else {
            return self.render_dialog_shell(
                cx,
                self.t("set_nickname"),
                div()
                    .child(Label::new(self.t("input_unavailable")))
                    .into_any_element(),
            );
        };
        let detected_text = match self.processes_state.get_process(entry_key) {
            Some(entry) => entry
                .record
                .project_nickname
                .clone()
                .map(|detected| {
                    let source = entry
                        .record
                        .project_nickname_source
                        .as_deref()
                        .map(|source| self.nickname_source_phrase(source))
                        .unwrap_or_else(|| self.t("auto_detect_source").to_string());
                    self.tf("detected_auto", &[("name", &detected), ("source", &source)])
                })
                .unwrap_or_else(|| self.t("no_nickname_detected").to_string()),
            None => String::new(),
        };
        let content = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Label::new(self.tf("nickname_help", &[("detected", &detected_text)])).text_sm())
            .child(Input::new(&input_entity))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("nickname-clear")
                            .small()
                            .ghost()
                            .label(self.t("remove_custom"))
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                this.confirm_change_nickname(entry_key, true, window, cx);
                            })),
                    )
                    .child(
                        Button::new("nickname-cancel")
                            .small()
                            .label(self.t("cancel"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.pending_dialog = None;
                                this.nickname_input = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("nickname-confirm")
                            .small()
                            .primary()
                            .label(self.t("save_nickname"))
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                this.confirm_change_nickname(entry_key, false, window, cx);
                            })),
                    ),
            );
        self.render_dialog_shell(
            cx,
            self.t("nickname_dialog_title"),
            content.into_any_element(),
        )
    }

    fn render_pending_dialog(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        match &self.pending_dialog {
            Some(PendingDialog::ProcessDetails(entry_key)) => Some(
                self.render_details_dialog(cx, *entry_key)
                    .into_any_element(),
            ),
            Some(PendingDialog::ConfirmKill(entry_key)) => Some(
                self.render_kill_confirm_dialog(cx, *entry_key)
                    .into_any_element(),
            ),
            Some(PendingDialog::ConfirmKillMany(keys)) => Some(
                self.render_kill_many_dialog(cx, keys.clone())
                    .into_any_element(),
            ),
            Some(PendingDialog::ChangePort(entry_key)) => Some(
                self.render_change_port_dialog(cx, *entry_key)
                    .into_any_element(),
            ),
            Some(PendingDialog::ProcessOutput(entry_key)) => {
                Some(self.render_output_dialog(cx, *entry_key).into_any_element())
            }
            Some(PendingDialog::NewProcess) => {
                Some(self.render_new_process_dialog(cx).into_any_element())
            }
            Some(PendingDialog::ChangeNickname(entry_key)) => Some(
                self.render_change_nickname_dialog(cx, *entry_key)
                    .into_any_element(),
            ),
            None => None,
        }
    }
}

impl Render for ProcessManagerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let main_content: gpui_kit::AnyElement = match self.active_page {
            ActivePage::Dashboard => self.render_dashboard_page(window, cx).into_any_element(),
            ActivePage::Traffic => self.render_traffic_page(cx).into_any_element(),
            ActivePage::Logs => self.render_logs_page(cx).into_any_element(),
            ActivePage::Configuration => self.render_configuration_page(cx).into_any_element(),
        };
        let padding = if viewport_width(window) < 860.0 {
            px(10.0)
        } else {
            px(16.0)
        };
        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            .relative()
            .bg(canvas_fill())
            .text_color(theme.foreground)
            .child(self.render_header(window, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_sidebar(window, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .p(padding)
                            .child(main_content),
                    ),
            );
        if let Some(dialog_element) = self.render_pending_dialog(cx) {
            root = root.child(dialog_element);
        }
        let _ = ProcessKind::Other;
        root
    }
}

#[cfg(test)]
mod tests {
    use super::{presented_columns, PresentedColumn};
    use crate::core::visible_columns::ColumnKind;

    #[test]
    fn narrow_window_drops_secondary_columns_and_merges_cpu_with_memory() {
        let presented = presented_columns(&ColumnKind::all_columns(), 1000.0);
        assert!(presented.contains(&PresentedColumn::CpuAndMemory));
        assert!(!presented.iter().any(|column| {
            matches!(
                column,
                PresentedColumn::Regular(
                    ColumnKind::ThreadCount
                        | ColumnKind::ConnectionCount
                        | ColumnKind::RunningTime
                        | ColumnKind::Address
                        | ColumnKind::MemoryUsage
                )
            )
        }));
        let wide = presented_columns(&ColumnKind::all_columns(), 1700.0);
        assert!(wide.contains(&PresentedColumn::Regular(ColumnKind::ThreadCount)));
        assert!(wide.contains(&PresentedColumn::Regular(ColumnKind::Address)));
    }
}

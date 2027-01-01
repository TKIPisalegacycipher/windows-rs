use super::bindings as native;
use super::items_stack_panel::IItemsStackPanel;
use super::*;
use native::{INonVirtualizingLayoutOverrides, INonVirtualizingLayoutOverrides_Impl};

mod webview_keys;
mod window_placement;

enum Handle {
    Generated(GeneratedHandle),
    TextBox(NativeTextBox),
    TreeView(NativeTreeView),
    TreeNode(NativeTreeNode),
    ListView(NativeListView),
    Data(IObservableMap<HSTRING, IInspectable>),
}

struct NativeListView {
    value: native::ListView,
    selection_changed: Rc<RefCell<NativeSelectionIndexEvent>>,
    drag_items_completed: Rc<RefCell<NativeStringListEvent>>,
    selected_keys_changed: Rc<RefCell<NativeKeysEvent>>,
    item_click: Rc<RefCell<NativeKeysEvent>>,
    _selection_changed: windows_core::EventRevoker,
    _item_click: windows_core::EventRevoker,
    _drag_items_completed: windows_core::EventRevoker,
    _container_content_changing: windows_core::EventRevoker,
    _settle: Rc<ListSettle>,
    item_min_height: Rc<Cell<Option<f64>>>,
    /// Set while `replace_items` replaces the items and restores the selection, so that the
    /// `SelectionChanged` events WinUI raises meanwhile are not reported one by one.
    selection_held: Rc<Cell<bool>>,
}

impl NativeListView {
    fn set_item_min_height(&self, height: Option<f64>) -> Result<(), WinUiError> {
        self.item_min_height.set(height);
        let containers = self.value.cast::<native::IItemContainerMapping>()?;
        let count = self
            .value
            .cast::<native::IItemsControl>()?
            .Items()?
            .Size()?;
        for index in 0..count {
            match containers.ContainerFromIndex(index as i32) {
                Ok(container) => set_list_container_min_height(&container, height)?,
                Err(error) if error.code().is_ok() => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}

struct NativeTreeView {
    value: native::TreeView,
    item_invoked: Rc<RefCell<NativeStringEvent>>,
    _item_invoked: windows_core::EventRevoker,
}

struct NativeTreeNode {
    value: native::TreeViewNode,
    text: HSTRING,
    content: Option<ObjectId>,
}

struct NativeTextBox {
    value: native::TextBox,
    event: Rc<RefCell<NativeTextEvent>>,
    observed_text: Rc<RefCell<Rc<str>>>,
    set_count: Cell<usize>,
    _text_changed: windows_core::EventRevoker,
}

struct NativeValueEvent<T> {
    revision: u64,
    callback: Option<Callback<T>>,
}

impl<T> Default for NativeValueEvent<T> {
    fn default() -> Self {
        Self {
            revision: 0,
            callback: None,
        }
    }
}

struct NativeRoutedValueEvent<T> {
    revision: u64,
    callback: Option<RoutedCallback<T>>,
}

impl<T> Default for NativeRoutedValueEvent<T> {
    fn default() -> Self {
        Self {
            revision: 0,
            callback: None,
        }
    }
}

type NativeBoolEvent = NativeValueEvent<bool>;
type NativeColorEvent = NativeValueEvent<Color>;
type NativeCharacterEventInfoEvent = NativeRoutedValueEvent<CharacterEventInfo>;
type NativeContentDialogResultEvent = NativeValueEvent<ContentDialogResult>;
type NativeDragKindEvent = NativeValueEvent<DragKind>;
type NativeDroppedDataEvent = NativeValueEvent<DroppedData>;
type NativeF64Event = NativeValueEvent<f64>;
type NativeFocusEventInfoEvent = NativeValueEvent<FocusEventInfo>;
type NativeOptionalBoolEvent = NativeValueEvent<Option<bool>>;
type NativeOptionalDateTimeEvent = NativeValueEvent<Option<DateTime>>;
type NativeOptionalF64Event = NativeValueEvent<Option<f64>>;
type NativeOptionalTimeSpanEvent = NativeValueEvent<Option<TimeSpan>>;
type NativeNavigationViewDisplayModeEvent = NativeValueEvent<NavigationViewDisplayMode>;
type NativePointerEventInfoEvent = NativeValueEvent<PointerEventInfo>;
type NativePointerWheelEventInfoEvent = NativeRoutedValueEvent<PointerWheelEventInfo>;
type NativeKeysEvent = NativeValueEvent<Vec<Key>>;
type NativeKeyEventInfoEvent = NativeRoutedValueEvent<KeyEventInfo>;
type NativeSelectionEvent = NativeValueEvent<Option<Rc<str>>>;
type NativeSelectionIndexEvent = NativeValueEvent<Option<usize>>;
type NativeTextEvent = NativeValueEvent<Rc<str>>;
type NativeStringEvent = NativeTextEvent;
type NativeStringListEvent = NativeValueEvent<Vec<String>>;
type NativeTeachingTipCloseReasonEvent = NativeValueEvent<TeachingTipCloseReason>;
type NativeUnitEvent = NativeValueEvent<()>;

/// Adapter state that generated native event handlers capture when they subscribe.
#[derive(Clone, Copy)]
struct EventContext<'a> {
    event_queue: &'a Rc<NativeEventQueue>,
    pending_focus_states: &'a Rc<RefCell<HashMap<ObjectId, ElementFocusState>>>,
}

enum GeneratedRevoker {
    Event(windows_core::EventRevoker),
    Property(PropertyChangedRevoker),
}

impl Drop for GeneratedRevoker {
    fn drop(&mut self) {
        match self {
            Self::Event(value) => _ = value,
            Self::Property(value) => _ = value,
        }
    }
}

struct PropertyChangedRevoker {
    object: native::DependencyObject,
    property: native::DependencyProperty,
    token: i64,
}

impl Drop for PropertyChangedRevoker {
    fn drop(&mut self) {
        let _ = self
            .object
            .UnregisterPropertyChangedCallback(&self.property, self.token);
    }
}

include!("../generated.rs");

struct QueuedEvent {
    object: ObjectId,
    event: EventId,
    revision: u64,
    payload: EventPayload,
    /// A pointer event's callback as it was when the input happened
    /// ([`WinUiAdapter::queue_event`], `EventDispatch::holds_callback`).
    held: Option<HeldCallback>,
}

/// The callback a queued pointer event keeps ([`QueuedEvent::held`]).
struct HeldCallback {
    callback: EventValue,
    /// Whether the element still has a callback for the event (replaced or not, but not removed).
    live: Rc<dyn Fn() -> bool>,
}

impl QueuedEvent {
    /// The callback this event goes to. A pointer event's is the one installed when the input
    /// happened, while the element still has a handler for it: a render can replace a callback
    /// whose closure captures data while the input it raised waits in the queue, and a drag
    /// re-renders on every move, so dropping the event would lose a move or the release
    /// (Okojo#2173). The old callback, not the new one, because the element may stand for
    /// something else by now (a recycled list row). Any other event's is `current`, the element's
    /// callback for it if it is still the one the event was queued under. The runtime takes a
    /// held callback only from a dispatch marked so (`EventDispatch::held`, in `native_event`).
    fn callback(&self, current: impl FnOnce() -> Option<EventValue>) -> Option<EventValue> {
        match &self.held {
            Some(held) => (held.live)().then(|| held.callback.clone()),
            None => current(),
        }
    }

    /// This event's dispatch to `callback` (from [`Self::callback`]): marked held for a pointer
    /// event that keeps its callback, which the runtime then takes even after a render replaced
    /// it (`EventDispatch::held`).
    fn dispatch(&self, callback: EventValue) -> EventDispatch {
        let dispatch = EventDispatch::new(self.object, self.event, callback, self.payload.clone());
        if self.held.is_some() {
            dispatch.held()
        } else {
            dispatch
        }
    }
}

struct QueuedNativeEvent {
    observation: Option<Observation>,
    event: Option<QueuedEvent>,
    retirement: Option<RetirementCompletion>,
    realization: Option<RealizationRequest>,
}

struct NativeSelectionItem {
    owner: ObjectId,
    object: ObjectId,
    value: IInspectable,
}

struct NativeContentDialogState {
    value: native::ContentDialog,
    owner: Option<ObjectId>,
    desired_open: bool,
    root: Option<native::XamlRoot>,
    loaded: Option<windows_core::EventRevoker>,
    /// The owner's theme, which the dialog takes while it has one ([`NativeDialogTheme`]).
    theme: Option<NativeDialogTheme>,
    pending_generation: Option<u64>,
    suppress_generation: Option<u64>,
    queued: bool,
    retired: bool,
    retained_handle: Option<GeneratedContentDialog>,
}

/// A dialog's theme, taken from its owner (Okojo#3035). WinUI shows a `ContentDialog` in its
/// `XamlRoot`'s popup layer, outside the owner's subtree, so a theme the window's content requests
/// never reaches it and it drew in the application's (the system's) theme. The dialog takes the
/// owner's `ActualTheme` when its owner is set and again as it is shown, and follows the owner's
/// `ActualThemeChanged` while it has that owner, so a dialog that is open follows a theme change.
///
/// An owner outside the live tree reports the application's theme and raises no
/// `ActualThemeChanged` when it enters the tree or its window's theme changes. So the apply at
/// show is what gives the right theme to a dialog whose owner was set before it was loaded (the
/// `Loaded` path in `set_content_dialog`, with no `XamlRoot` yet).
struct NativeDialogTheme {
    owner: native::IFrameworkElement,
    _changed: windows_core::EventRevoker,
}

impl NativeDialogTheme {
    fn follow(
        dialog: &native::ContentDialog,
        owner: &native::UIElement,
    ) -> Result<Self, WinUiError> {
        let owner = owner.cast::<native::IFrameworkElement>()?;
        let target = dialog.cast::<native::IFrameworkElement>()?;
        target.SetRequestedTheme(owner.ActualTheme()?)?;
        let changed = owner.ActualThemeChanged(move |sender, _| {
            let Some(sender) = sender.as_ref() else {
                return;
            };
            if let Err(error) = sender
                .ActualTheme()
                .and_then(|theme| target.SetRequestedTheme(theme))
            {
                report_error(error);
            }
        })?;
        Ok(Self {
            owner,
            _changed: changed,
        })
    }

    /// Gives `dialog` the owner's theme now.
    fn apply(&self, dialog: &native::ContentDialog) -> Result<(), WinUiError> {
        dialog
            .cast::<native::IFrameworkElement>()?
            .SetRequestedTheme(self.owner.ActualTheme()?)?;
        Ok(())
    }
}

/// What a new declaration of a menu does to the one its element holds ([`NativeMenu::update`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MenuChange {
    /// Taken in place: new callbacks for the same items, or items the flyout builds as it next
    /// opens. An open flyout stays open.
    Kept,
    /// The flyout has to be hidden and built again.
    Replaced,
}

/// Whether `host`'s flyout builds its items as it opens (`LazyMenu`), rather than as it is
/// declared: a button's and a context menu's. A menu bar item owns its items.
fn builds_as_it_opens(host: MenuHost) -> bool {
    matches!(host, MenuHost::Button | MenuHost::Context)
}

impl NativeMenu {
    /// `menu` at `revision` on a `host` element, before any native flyout is attached: the
    /// adapter adds its flyout and handlers, and a test drives it with a fake flyout.
    fn declared(host: MenuHost, menu: &Menu, revision: u64) -> Self {
        Self {
            menu: menu.clone(),
            revision,
            flyout: None,
            context_flyout: None,
            lazy: builds_as_it_opens(host)
                .then(|| Rc::new(RefCell::new(LazyMenu::new(menu, revision)))),
            _revokers: Vec::new(),
        }
    }

    /// A new declaration of this menu: taken in place, or left for the caller to replace.
    fn update(&mut self, menu: &Menu, revision: u64) -> MenuChange {
        if let Some(lazy) = &self.lazy {
            lazy.borrow_mut().update(menu, revision);
        } else if self.revision != revision {
            return MenuChange::Replaced;
        }
        self.menu.clone_from(menu);
        self.revision = revision;
        MenuChange::Kept
    }

    /// The dispatch of a click on an item built at `revision`, if it counts: the latest items'
    /// go to the menu's callback, and those of the items an open flyout still shows to the
    /// callback declared with them (`LazyMenu::shown`).
    fn click(
        &self,
        object: ObjectId,
        revision: u64,
        payload: EventPayload,
    ) -> Option<EventDispatch> {
        let dispatch = |callback: Callback<Key>| {
            EventDispatch::new(
                object,
                EventId::MenuItemInvoked,
                EventValue::Key(callback),
                payload,
            )
        };
        if revision == self.revision {
            return Some(dispatch(self.menu.on_click.clone()));
        }
        let shown = self.lazy.as_ref()?.borrow().shown_click(revision)?;
        Some(dispatch(shown).held())
    }
}

/// A RichTextBlock's hyperlinks' clicks (`RichText::on_link_click`).
struct NativeRichTextLinks {
    callback: Callback<Rc<str>>,
    _revokers: Vec<windows_core::EventRevoker>,
}

struct NativeMenu {
    menu: Menu,
    revision: u64,
    flyout: Option<native::MenuFlyout>,
    context_flyout: Option<native::FlyoutBase>,
    /// A button's or context menu's items, built as it opens (`LazyMenu`).
    lazy: Option<Rc<RefCell<LazyMenu>>>,
    _revokers: Vec<windows_core::EventRevoker>,
}

/// A button's or context menu's items, built from the latest declaration as its flyout opens:
/// the element keeps one flyout while its menu changes, and a menu nobody opens builds no items.
/// A menu on every row of a long list then costs one empty flyout per realized row. A menu can
/// change while it is open: a row's (its row selected by the right-click that opened it), or a
/// button's when a sync changes its items (Okojo#2552). The open flyout stays open on the items
/// it shows, and their clicks still count and reach the callback declared with them, as the
/// latest one may not know them or may read their keys differently. The next opening builds the
/// latest items.
struct LazyMenu {
    /// The latest declaration.
    menu: Menu,
    revision: u64,
    /// The flyout holds `menu`'s items at `revision`.
    built: bool,
    /// The revision of the items the flyout holds, and the latest click callback declared with
    /// them. It keeps that callback, and what its closure captures, alive until the next opening
    /// builds new items (or the element's menu goes).
    shown: Option<(u64, Callback<Key>)>,
    revokers: Vec<windows_core::EventRevoker>,
}

impl LazyMenu {
    fn new(menu: &Menu, revision: u64) -> Self {
        Self {
            menu: menu.clone(),
            revision,
            built: false,
            shown: None,
            revokers: Vec::new(),
        }
    }

    /// The callback a click on the items built at `revision` goes to, if the flyout holds them
    /// and a newer menu replaced them; the latest items' clicks go to `menu`'s.
    fn shown_click(&self, revision: u64) -> Option<Callback<Key>> {
        match &self.shown {
            Some((shown, on_click)) if *shown == revision && revision != self.revision => {
                Some(on_click.clone())
            }
            _ => None,
        }
    }

    /// A new declaration. New items are built again as the flyout next opens; new callbacks for
    /// the same items answer their clicks at once.
    fn update(&mut self, menu: &Menu, revision: u64) {
        if revision == self.revision {
            if let Some((shown, on_click)) = &mut self.shown
                && *shown == revision
            {
                on_click.clone_from(&menu.on_click);
            }
        } else {
            self.built = false;
        }
        self.menu.clone_from(menu);
        self.revision = revision;
    }

    /// Whether opening has to build the items.
    fn needs_build(&self) -> bool {
        !self.built
    }

    /// The flyout now holds `menu`'s items at `revision`, whose items' handlers `revokers` hold.
    fn built(&mut self, revokers: Vec<windows_core::EventRevoker>) {
        self.revokers = revokers;
        self.built = true;
        self.shown = Some((self.revision, self.menu.on_click.clone()));
    }
}

/// Fills `flyout` with `lazy`'s items as it opens, unless it holds them already.
fn fill_lazy_menu(
    flyout: &native::MenuFlyout,
    lazy: &RefCell<LazyMenu>,
    event_queue: &Rc<NativeEventQueue>,
    target: ObjectId,
) -> Result<(), WinUiError> {
    let mut lazy = lazy.borrow_mut();
    if !lazy.needs_build() {
        return Ok(());
    }
    let output = flyout.Items()?;
    output.Clear()?;
    let mut revokers = Vec::new();
    build_menu_items(
        &lazy.menu.items,
        &output,
        &mut revokers,
        event_queue,
        target,
        lazy.revision,
    )?;
    lazy.built(revokers);
    Ok(())
}

/// Tells `target`'s menu that its flyout is opening (`Menu::on_opening`). The menu's current
/// callback answers, whatever revision its items carry: it is the flyout itself that opens.
fn queue_menu_opening(event_queue: &Rc<NativeEventQueue>, target: ObjectId) {
    queue_menu_event(event_queue, target, EventId::MenuOpening);
}

/// Tells `target`'s menu that its flyout closed (`Menu::on_closed`), as `queue_menu_opening`.
fn queue_menu_closed(event_queue: &Rc<NativeEventQueue>, target: ObjectId) {
    queue_menu_event(event_queue, target, EventId::MenuClosed);
}

fn queue_menu_event(event_queue: &Rc<NativeEventQueue>, target: ObjectId, event: EventId) {
    event_queue.queue(
        None,
        Some(QueuedEvent {
            object: target,
            event,
            revision: 0,
            payload: EventPayload::Unit,
            held: None,
        }),
    );
    WinUiAdapter::schedule_event_wake(event_queue);
}

struct NativeCommandBarFlyout {
    flyout: CommandBarFlyout,
    revision: u64,
    native: native::CommandBarFlyout,
    _revokers: Vec<windows_core::EventRevoker>,
    images: Vec<Rc<NativeImageSource>>,
}

struct NativeContentDialogRoot {
    root: native::XamlRoot,
    schedule: ContentDialogSchedule,
}

#[derive(Default)]
struct ContentDialogSchedule {
    active: Option<(ObjectId, u64)>,
    queue: VecDeque<ObjectId>,
}

impl ContentDialogSchedule {
    fn enqueue(&mut self, dialog: ObjectId) {
        if !self.queue.contains(&dialog) {
            self.queue.push_back(dialog);
        }
    }

    fn cancel(&mut self, dialog: ObjectId) {
        self.queue.retain(|current| *current != dialog);
    }

    fn next(&mut self) -> Option<ObjectId> {
        self.queue.pop_front()
    }

    fn begin(&mut self, dialog: ObjectId, generation: u64) {
        self.active = Some((dialog, generation));
    }

    fn complete(&mut self, dialog: ObjectId, generation: u64) -> bool {
        if self.active != Some((dialog, generation)) {
            return false;
        }
        self.active = None;
        true
    }
}

#[derive(Default)]
struct NativeContentDialogScheduler {
    dialogs: HashMap<ObjectId, NativeContentDialogState>,
    roots: Vec<NativeContentDialogRoot>,
    next_generation: u64,
}

#[derive(Default)]
struct NativeEventQueue {
    events: RefCell<VecDeque<QueuedNativeEvent>>,
    errors: RefCell<VecDeque<WinUiError>>,
    feedback: RefCell<FeedbackState>,
    selection_items: RefCell<Vec<NativeSelectionItem>>,
    waker: RefCell<Option<Rc<dyn Fn()>>>,
    wake_pending: Cell<bool>,
    content_dialogs: RefCell<NativeContentDialogScheduler>,
}

enum ObservationSubscription {
    SwapChainPanel {
        _rendering: windows_core::EventRevoker,
        _scale: windows_core::EventRevoker,
        _size: windows_core::EventRevoker,
    },
    ImageScale {
        _changed: Rc<RefCell<Option<windows_core::EventRevoker>>>,
        _loaded: windows_core::EventRevoker,
    },
    CompositionHost {
        _changed: Rc<RefCell<Option<windows_core::EventRevoker>>>,
        _loaded: windows_core::EventRevoker,
        _size: windows_core::EventRevoker,
    },
    MenuScroll {
        _view: Rc<RefCell<Option<windows_core::EventRevoker>>>,
        _loaded: windows_core::EventRevoker,
    },
    VisibleRange {
        _view: Rc<RefCell<Option<VisibleRangeRevokers>>>,
        _loaded: windows_core::EventRevoker,
        _size: windows_core::EventRevoker,
    },
}

/// What a list's visible-range observation holds once its scroller and items panel are found.
struct VisibleRangeRevokers {
    _view: windows_core::EventRevoker,
    _panel_size: windows_core::EventRevoker,
}

struct WebViewInitialization {
    /// What starts the core: `EnsureCoreWebView2Async`'s action, or the default environment's
    /// creation (`webview_keys::create_default_environment`) that comes first.
    _action: Option<IInspectable>,
    _loaded: Option<windows_core::EventRevoker>,
    _initialized: windows_core::EventRevoker,
    completions: Vec<Callback<Result<windows_core::IUnknown, IntegrationError>>>,
}

/// A WebView2's accelerator keys (`ElementRef<WebView2>::request_accelerator_keys`).
struct WebViewKeys {
    /// The app's callback, the latest requested.
    on_key: Rc<RefCell<RoutedCallback<KeyEventInfo>>>,
    /// Requests waiting for the keys to be connected.
    completions: Vec<Callback<Result<(), IntegrationError>>>,
    /// The controller's `AcceleratorKeyPressed`, once connected.
    pressed: Option<windows_core::EventRevoker>,
    /// The environment the core starts in, made once for the view (`start_webview_core`), so
    /// every start, and WinUI's own restart after a browser-process failure, sees the same one.
    environment: WebViewKeysEnvironment,
}

/// Where a [`WebViewKeys`]'s environment is.
enum WebViewKeysEnvironment {
    /// Not made: the core hasn't started.
    Unmade,
    /// The default environment is being created; its completion starts the core.
    Creating,
    /// The proxy (`webview_keys::proxy_environment`) the core starts in.
    Made(windows_core::IUnknown),
}

/// Completes `completions` with `result`. Called with no adapter state borrowed: a completion is
/// the app's code.
fn complete_webview_keys(
    completions: Vec<Callback<Result<(), IntegrationError>>>,
    result: &Result<(), IntegrationError>,
) {
    for completion in completions {
        completion.call(result.clone());
    }
}

impl NativeEventQueue {
    fn observe(&self, object: ObjectId, event: EventId, observation: Observation) -> bool {
        self.feedback
            .borrow_mut()
            .observe(object, event, observation)
    }

    fn queue(&self, observation: Option<Observation>, event: Option<QueuedEvent>) {
        self.events.borrow_mut().push_back(QueuedNativeEvent {
            observation,
            event,
            retirement: None,
            realization: None,
        });
    }

    fn queue_realization(self: &Rc<Self>, request: RealizationRequest) {
        let mut events = self.events.borrow_mut();
        let request = coalesce_queued_realization(&mut events, request);
        events.push_back(QueuedNativeEvent {
            observation: None,
            event: None,
            retirement: None,
            realization: Some(request),
        });
        drop(events);
        WinUiAdapter::schedule_event_wake(self);
    }
}

fn coalesce_queued_realization(
    events: &mut VecDeque<QueuedNativeEvent>,
    request: RealizationRequest,
) -> RealizationRequest {
    let RealizationRequest::Recycle {
        collection,
        container,
        source_revision,
    } = request
    else {
        return request;
    };
    let pending = events.iter().rposition(|event| {
        matches!(
            event.realization,
            Some(RealizationRequest::Realize {
                collection: pending_collection,
                container: pending_container,
                ..
            }) if pending_collection == collection && pending_container == container
        )
    });
    if let Some(pending) = pending {
        events.remove(pending);
        RealizationRequest::Cancel {
            collection,
            container,
            source_revision,
        }
    } else {
        request
    }
}

impl NativeContentDialogScheduler {
    fn create(&mut self, object: ObjectId, value: native::ContentDialog) {
        self.dialogs.insert(
            object,
            NativeContentDialogState {
                value,
                owner: None,
                desired_open: false,
                root: None,
                loaded: None,
                theme: None,
                pending_generation: None,
                suppress_generation: None,
                queued: false,
                retired: false,
                retained_handle: None,
            },
        );
    }

    fn root_index(&self, root: &native::XamlRoot) -> Option<usize> {
        self.roots.iter().position(|state| state.root == *root)
    }

    fn ensure_root(&mut self, root: native::XamlRoot) -> usize {
        if let Some(index) = self.root_index(&root) {
            index
        } else {
            self.roots.push(NativeContentDialogRoot {
                root,
                schedule: ContentDialogSchedule::default(),
            });
            self.roots.len() - 1
        }
    }

    fn remove_from_queues(&mut self, dialog: ObjectId) {
        for root in &mut self.roots {
            root.schedule.cancel(dialog);
        }
        if let Some(state) = self.dialogs.get_mut(&dialog) {
            state.queued = false;
        }
    }

    fn set_root(&mut self, dialog: ObjectId, root: native::XamlRoot) -> Result<(), WinUiError> {
        self.remove_from_queues(dialog);
        let state = self
            .dialogs
            .get_mut(&dialog)
            .ok_or(WinUiError::MissingObject(dialog))?;
        state
            .value
            .cast::<native::IUIElement>()?
            .SetXamlRoot(&root)?;
        state.root = Some(root);
        state.loaded = None;
        if state.desired_open && state.pending_generation.is_none() {
            self.enqueue(dialog)?;
        }
        Ok(())
    }

    fn enqueue(&mut self, dialog: ObjectId) -> Result<(), WinUiError> {
        let root = self
            .dialogs
            .get(&dialog)
            .ok_or(WinUiError::MissingObject(dialog))?
            .root
            .clone();
        let Some(root) = root else {
            return Ok(());
        };
        let index = self.ensure_root(root);
        self.roots[index].schedule.enqueue(dialog);
        self.dialogs.get_mut(&dialog).unwrap().queued = true;
        Ok(())
    }

    fn set_open(
        &mut self,
        dialog: ObjectId,
        open: bool,
    ) -> Result<Option<native::ContentDialog>, WinUiError> {
        let state = self
            .dialogs
            .get_mut(&dialog)
            .ok_or(WinUiError::MissingObject(dialog))?;
        if state.desired_open == open {
            return Ok(None);
        }
        state.desired_open = open;
        if !open {
            let pending = state.pending_generation;
            let value = state.value.clone();
            self.remove_from_queues(dialog);
            if let Some(generation) = pending {
                self.dialogs.get_mut(&dialog).unwrap().suppress_generation = Some(generation);
                return Ok(Some(value));
            }
            return Ok(None);
        }
        if state.pending_generation.is_some() {
            self.enqueue(dialog)?;
            return Ok(None);
        }
        self.enqueue(dialog)?;
        self.start_next_for_dialog(dialog)?;
        Ok(None)
    }

    fn start_next_for_dialog(&mut self, dialog: ObjectId) -> Result<(), WinUiError> {
        let Some(root) = self
            .dialogs
            .get(&dialog)
            .and_then(|state| state.root.clone())
        else {
            return Ok(());
        };
        self.start_next(&root)
    }

    fn start_next(&mut self, root: &native::XamlRoot) -> Result<(), WinUiError> {
        let Some(index) = self.root_index(root) else {
            return Ok(());
        };
        if self.roots[index].schedule.active.is_some() {
            return Ok(());
        }
        while let Some(dialog) = self.roots[index].schedule.next() {
            let eligible = self.dialogs.get(&dialog).is_some_and(|state| {
                state.desired_open
                    && !state.retired
                    && state.pending_generation.is_none()
                    && state.root.as_ref().is_some_and(|current| current == root)
            });
            if !eligible {
                if let Some(state) = self.dialogs.get_mut(&dialog) {
                    state.queued = false;
                }
                continue;
            }
            self.next_generation = self.next_generation.wrapping_add(1);
            let generation = self.next_generation;
            let value = {
                let state = self.dialogs.get_mut(&dialog).unwrap();
                state.queued = false;
                state.pending_generation = Some(generation);
                state.suppress_generation = None;
                state
                    .value
                    .cast::<native::IUIElement>()?
                    .SetXamlRoot(root)?;
                // Best-effort: a theme that can't be read leaves the dialog in the one it has, and
                // must not keep it from showing (or leave it pending forever).
                if let Some(theme) = &state.theme {
                    _ = theme.apply(&state.value);
                }
                state.value.clone()
            };
            self.roots[index].schedule.begin(dialog, generation);
            if let Err(error) = show_content_dialog(&value) {
                self.roots[index].schedule.active = None;
                self.dialogs.get_mut(&dialog).unwrap().pending_generation = None;
                return Err(error);
            }
            break;
        }
        Ok(())
    }

    fn closed(
        &mut self,
        dialog: ObjectId,
        generation: u64,
    ) -> Result<(bool, Option<native::XamlRoot>), WinUiError> {
        let state = self
            .dialogs
            .get_mut(&dialog)
            .ok_or(WinUiError::MissingObject(dialog))?;
        if state.pending_generation != Some(generation) {
            return Ok((false, None));
        }
        let root = state.root.clone();
        let dispatch = state.suppress_generation != Some(generation);
        state.pending_generation = None;
        state.suppress_generation = None;
        if state.desired_open && !state.retired {
            self.enqueue(dialog)?;
        }
        if let Some(root) = &root
            && let Some(index) = self.root_index(root)
        {
            self.roots[index].schedule.complete(dialog, generation);
        }
        Ok((dispatch, root))
    }

    fn cleanup_retired(&mut self) {
        let retired = self
            .dialogs
            .iter()
            .filter_map(|(object, state)| {
                (state.retired && state.pending_generation.is_none()).then_some(*object)
            })
            .collect::<Vec<_>>();
        for object in retired {
            self.remove_from_queues(object);
            self.dialogs.remove(&object);
        }
        self.roots
            .retain(|root| root.schedule.active.is_some() || !root.schedule.queue.is_empty());
    }

    fn retire(
        &mut self,
        dialog: ObjectId,
        handle: GeneratedContentDialog,
    ) -> Result<bool, WinUiError> {
        let state = self
            .dialogs
            .get_mut(&dialog)
            .ok_or(WinUiError::MissingObject(dialog))?;
        state.retired = true;
        state.owner = None;
        state.loaded = None;
        state.theme = None;
        state.desired_open = false;
        let pending = state.pending_generation.is_some();
        let _ = state;
        self.remove_from_queues(dialog);
        if pending {
            self.dialogs.get_mut(&dialog).unwrap().retained_handle = Some(handle);
            Ok(true)
        } else {
            self.dialogs.remove(&dialog);
            Ok(false)
        }
    }

    fn reset(&mut self) {
        for state in self.dialogs.values_mut() {
            state.desired_open = false;
            state.loaded = None;
            if let Some(generation) = state.pending_generation {
                state.suppress_generation = Some(generation);
                _ = state.value.Hide();
            }
        }
        for root in &mut self.roots {
            root.schedule.queue.clear();
        }
    }
}

fn content_dialog_result(value: native::ContentDialogResult) -> ContentDialogResult {
    match value {
        native::ContentDialogResult::Primary => ContentDialogResult::Primary,
        native::ContentDialogResult::Secondary => ContentDialogResult::Secondary,
        _ => ContentDialogResult::None,
    }
}

fn show_content_dialog(value: &native::ContentDialog) -> Result<(), WinUiError> {
    match value.ShowAsync() {
        Ok(operation) => {
            drop(operation);
            Ok(())
        }
        Err(error) if error.code().is_ok() => Ok(()),
        Err(error) => Err(error.into()),
    }
}

implement_decl! {
    impl NativeElementFactory as NativeElementFactory_Impl: [IElementFactory]
}

struct NativeElementFactory {
    collection: ObjectId,
    queue: Rc<NativeEventQueue>,
    source_revision: Rc<Cell<u64>>,
    shells: Rc<RealizedShells>,
}

struct NativeVirtualItems {
    _factory: IElementFactory,
    source: ComObject<NativeVirtualSource>,
    source_revision: Rc<Cell<u64>>,
    shells: Rc<RealizedShells>,
}

impl NativeVirtualItems {
    fn new(
        repeater: &native::ItemsRepeater,
        collection: ObjectId,
        item_count: usize,
        source_revision: u64,
        queue: Rc<NativeEventQueue>,
    ) -> Result<Self, windows_core::Error> {
        let shells = Rc::new(RealizedShells::default());
        let source_revision = Rc::new(Cell::new(source_revision));
        let factory: IElementFactory = ComObject::new(NativeElementFactory {
            collection,
            queue,
            source_revision: Rc::clone(&source_revision),
            shells: Rc::clone(&shells),
        })
        .into_interface();
        let source = ComObject::new(NativeVirtualSource::new(item_count)?);
        let source_interface: IObservableVector<IInspectable> = source.to_interface();
        repeater.SetItemTemplate(&factory)?;
        repeater.SetItemsSource(&source_interface)?;
        Ok(Self {
            _factory: factory,
            source,
            source_revision,
            shells,
        })
    }

    fn reset(&self, item_count: usize, source_revision: u64) -> windows_core::Result<()> {
        let item_count = virtual_item_count(item_count)?;
        self.source_revision.set(source_revision);
        self.source.reset(item_count);
        Ok(())
    }
}

const E_BOUNDS: HRESULT = HRESULT(0x8000000B_u32 as i32);
const E_ILLEGAL_METHOD_CALL: HRESULT = HRESULT(0x8000000E_u32 as i32);

type NativeObservableVector = IObservableVector<IInspectable>;
type NativeVector = IVector<IInspectable>;
type NativeVectorView = IVectorView<IInspectable>;
type NativeIterable = IIterable<IInspectable>;
type NativeIterator = IIterator<IInspectable>;
type NativeVectorChangedEventArgs = IVectorChangedEventArgs;

implement_decl! {
    impl NativeVirtualSource as NativeVirtualSource_Impl: [
        NativeObservableVector,
        NativeVector,
        NativeVectorView,
        NativeIterable,
    ]
}

struct NativeVirtualSource {
    item_count: AtomicU32,
    handlers: WinEvent<VectorChangedEventHandler<IInspectable>>,
}

impl NativeVirtualSource {
    fn new(count: usize) -> windows_core::Result<Self> {
        Ok(Self {
            item_count: AtomicU32::new(virtual_item_count(count)?),
            handlers: WinEvent::new(),
        })
    }
}

impl NativeVirtualSource_Impl {
    fn count(&self) -> u32 {
        self.item_count.load(Ordering::Acquire)
    }

    fn get_at(&self, index: u32) -> windows_core::Result<IInspectable> {
        if index >= self.count() {
            return Err(E_BOUNDS.into());
        }
        virtual_item_value(index)
    }

    fn index_of(&self, value: Ref<IInspectable>, result: &mut u32) -> windows_core::Result<bool> {
        let value = value
            .ok()?
            .cast::<windows_reference::IReference<i32>>()?
            .Value()?;
        let Ok(value) = u32::try_from(value) else {
            *result = 0;
            return Ok(false);
        };
        if value < self.count() {
            *result = value;
            Ok(true)
        } else {
            *result = 0;
            Ok(false)
        }
    }

    fn get_many(
        &self,
        start_index: u32,
        items: &mut [Option<IInspectable>],
    ) -> windows_core::Result<u32> {
        let count = self.count();
        if start_index >= count {
            return Ok(0);
        }
        let available = usize::try_from(count - start_index)
            .map_err(|_| windows_core::Error::new(E_BOUNDS, "item count exceeds usize"))?;
        let actual = available.min(items.len());
        for (offset, item) in items[..actual].iter_mut().enumerate() {
            let offset = u32::try_from(offset)
                .map_err(|_| windows_core::Error::new(E_BOUNDS, "item buffer is too large"))?;
            *item = Some(virtual_item_value(start_index + offset)?);
        }
        u32::try_from(actual)
            .map_err(|_| windows_core::Error::new(E_BOUNDS, "item buffer is too large"))
    }

    fn read_only_error() -> windows_core::Error {
        windows_core::Error::new(E_ILLEGAL_METHOD_CALL, "virtual item source is read-only")
    }

    fn reset(&self, count: u32) {
        self.item_count.store(count, Ordering::Release);
        let source: IObservableVector<IInspectable> = self.to_object().into_interface();
        let args: IVectorChangedEventArgs =
            ComObject::new(NativeVirtualChangedEventArgs).into_interface();
        self.handlers
            .call(|handler: &VectorChangedEventHandler<IInspectable>| {
                handler.Invoke(&source, &args)
            });
    }
}

impl IObservableVector_Impl<IInspectable> for NativeVirtualSource_Impl {
    fn VectorChanged(
        &self,
        handler: Ref<VectorChangedEventHandler<IInspectable>>,
    ) -> windows_core::Result<i64> {
        self.handlers.add(handler.ok()?)
    }

    fn RemoveVectorChanged(&self, token: i64) -> windows_core::Result<()> {
        self.handlers.remove(token);
        Ok(())
    }
}

impl IIterable_Impl<IInspectable> for NativeVirtualSource_Impl {
    fn First(&self) -> windows_core::Result<IIterator<IInspectable>> {
        Ok(ComObject::new(NativeVirtualSourceIterator {
            source: self.to_object(),
            current: AtomicU32::new(0),
        })
        .into_interface())
    }
}

impl IVector_Impl<IInspectable> for NativeVirtualSource_Impl {
    fn GetAt(&self, index: u32) -> windows_core::Result<IInspectable> {
        self.get_at(index)
    }

    fn Size(&self) -> windows_core::Result<u32> {
        Ok(self.count())
    }

    fn GetView(&self) -> windows_core::Result<IVectorView<IInspectable>> {
        Ok(self.to_object().into_interface())
    }

    fn IndexOf(&self, value: Ref<IInspectable>, result: &mut u32) -> windows_core::Result<bool> {
        self.index_of(value, result)
    }

    fn SetAt(&self, _index: u32, _value: Ref<IInspectable>) -> windows_core::Result<()> {
        Err(Self::read_only_error())
    }

    fn InsertAt(&self, _index: u32, _value: Ref<IInspectable>) -> windows_core::Result<()> {
        Err(Self::read_only_error())
    }

    fn RemoveAt(&self, _index: u32) -> windows_core::Result<()> {
        Err(Self::read_only_error())
    }

    fn Append(&self, _value: Ref<IInspectable>) -> windows_core::Result<()> {
        Err(Self::read_only_error())
    }

    fn RemoveAtEnd(&self) -> windows_core::Result<()> {
        Err(Self::read_only_error())
    }

    fn Clear(&self) -> windows_core::Result<()> {
        Err(Self::read_only_error())
    }

    fn GetMany(
        &self,
        start_index: u32,
        items: &mut [Option<IInspectable>],
    ) -> windows_core::Result<u32> {
        self.get_many(start_index, items)
    }

    fn ReplaceAll(&self, _items: &[Option<IInspectable>]) -> windows_core::Result<()> {
        Err(Self::read_only_error())
    }
}

impl IVectorView_Impl<IInspectable> for NativeVirtualSource_Impl {
    fn GetAt(&self, index: u32) -> windows_core::Result<IInspectable> {
        self.get_at(index)
    }

    fn Size(&self) -> windows_core::Result<u32> {
        Ok(self.count())
    }

    fn IndexOf(&self, value: Ref<IInspectable>, result: &mut u32) -> windows_core::Result<bool> {
        self.index_of(value, result)
    }

    fn GetMany(
        &self,
        start_index: u32,
        items: &mut [Option<IInspectable>],
    ) -> windows_core::Result<u32> {
        self.get_many(start_index, items)
    }
}

implement_decl! {
    impl NativeVirtualSourceIterator as NativeVirtualSourceIterator_Impl: [
        NativeIterator,
    ]
}

struct NativeVirtualSourceIterator {
    source: ComObject<NativeVirtualSource>,
    current: AtomicU32,
}

impl IIterator_Impl<IInspectable> for NativeVirtualSourceIterator_Impl {
    fn Current(&self) -> windows_core::Result<IInspectable> {
        self.source.get_at(self.current.load(Ordering::Acquire))
    }

    fn HasCurrent(&self) -> windows_core::Result<bool> {
        Ok(self.current.load(Ordering::Acquire) < self.source.count())
    }

    fn MoveNext(&self) -> windows_core::Result<bool> {
        let count = self.source.count();
        let current = self.current.load(Ordering::Acquire);
        if current < count {
            self.current.store(current + 1, Ordering::Release);
        }
        Ok(current.saturating_add(1) < count)
    }

    fn GetMany(&self, items: &mut [Option<IInspectable>]) -> windows_core::Result<u32> {
        let current = self.current.load(Ordering::Acquire);
        let actual = self.source.get_many(current, items)?;
        self.current
            .store(current.saturating_add(actual), Ordering::Release);
        Ok(actual)
    }
}

implement_decl! {
    impl NativeVirtualChangedEventArgs as NativeVirtualChangedEventArgs_Impl: [
        NativeVectorChangedEventArgs,
    ]
}

struct NativeVirtualChangedEventArgs;

impl IVectorChangedEventArgs_Impl for NativeVirtualChangedEventArgs_Impl {
    fn CollectionChange(&self) -> windows_core::Result<CollectionChange> {
        Ok(CollectionChange::Reset)
    }

    fn Index(&self) -> windows_core::Result<u32> {
        Ok(0)
    }
}

#[derive(Default)]
struct RealizedShells {
    pool: RefCell<ShellPool<native::ContentControl>>,
}

struct ShellPool<T> {
    available: Vec<T>,
    next: u64,
    retired: HashSet<RealizedContainer>,
    shells: HashMap<RealizedContainer, T>,
}

impl<T> Default for ShellPool<T> {
    fn default() -> Self {
        Self {
            available: Vec::new(),
            next: 0,
            retired: HashSet::new(),
            shells: HashMap::new(),
        }
    }
}

impl<T: Clone> ShellPool<T> {
    fn take(
        &mut self,
        create: impl FnOnce() -> Result<T, windows_core::Error>,
    ) -> Result<(RealizedContainer, T), windows_core::Error> {
        let container = RealizedContainer(self.next);
        self.next = self.next.checked_add(1).ok_or_else(|| {
            windows_core::Error::new(native::E_FAIL, "container identity exhausted")
        })?;
        let shell = if let Some(shell) = self.available.pop() {
            shell
        } else {
            create()?
        };
        self.shells.insert(container, shell.clone());
        Ok((container, shell))
    }

    fn retire(&mut self, container: RealizedContainer) -> bool {
        let Some(shell) = self.shells.remove(&container) else {
            return false;
        };
        self.available.push(shell);
        self.retired.insert(container);
        true
    }

    fn acknowledge_recycle(&mut self, container: RealizedContainer) {
        self.retired.remove(&container);
    }
}

impl ShellPool<native::ContentControl> {
    fn recycle(
        &mut self,
        element: &native::UIElement,
    ) -> Result<Option<RealizedContainer>, windows_core::Error> {
        let Some((container, shell)) = self.shells.iter().find_map(|(container, shell)| {
            (shell.cast::<native::UIElement>().as_ref() == Ok(element))
                .then(|| (*container, shell.clone()))
        }) else {
            return Ok(None);
        };
        shell.SetContent(None::<&IInspectable>)?;
        if !self.retire(container) {
            return Err(windows_core::Error::new(
                native::E_FAIL,
                "realized container retired twice",
            ));
        }
        Ok(Some(container))
    }
}

impl RealizedShells {
    fn take(&self) -> Result<(RealizedContainer, native::UIElement), windows_core::Error> {
        let (container, shell) = self.pool.borrow_mut().take(native::ContentControl::new)?;
        Ok((container, shell.cast()?))
    }

    fn recycle(
        &self,
        element: &native::UIElement,
    ) -> Result<Option<RealizedContainer>, windows_core::Error> {
        self.pool.borrow_mut().recycle(element)
    }

    fn set_content(
        &self,
        container: RealizedContainer,
        content: Option<&native::UIElement>,
    ) -> Result<(), windows_core::Error> {
        let pool = self.pool.borrow();
        let Some(shell) = pool.shells.get(&container) else {
            return if content.is_none() && pool.retired.contains(&container) {
                Ok(())
            } else {
                Err(windows_core::Error::new(
                    native::E_FAIL,
                    "missing realized container",
                ))
            };
        };
        if let Some(content) = content {
            shell.SetContent(content)
        } else {
            shell.SetContent(None::<&IInspectable>)
        }
    }

    fn acknowledge_recycle(&self, container: RealizedContainer) -> Result<(), windows_core::Error> {
        self.pool.borrow_mut().acknowledge_recycle(container);
        Ok(())
    }
}

impl native::IElementFactory_Impl for NativeElementFactory_Impl {
    fn GetElement(
        &self,
        args: Ref<native::ElementFactoryGetArgs>,
    ) -> windows_core::Result<native::UIElement> {
        let data = args.ok()?.Data()?;
        let value = data.cast::<windows_reference::IReference<i32>>()?.Value()?;
        let index = usize::try_from(value)
            .map_err(|_| windows_core::Error::new(native::E_FAIL, "negative item index"))?;
        let (container, element) = self.shells.take()?;
        self.queue.queue_realization(RealizationRequest::Realize {
            collection: self.collection,
            container,
            index,
            source_revision: self.source_revision.get(),
        });
        Ok(element)
    }

    fn RecycleElement(
        &self,
        args: Ref<native::ElementFactoryRecycleArgs>,
    ) -> windows_core::Result<()> {
        let element = args.ok()?.Element()?;
        let container = self.shells.recycle(&element)?.ok_or_else(|| {
            windows_core::Error::new(native::E_FAIL, "element factory received an unknown shell")
        })?;
        self.queue.queue_realization(RealizationRequest::Recycle {
            collection: self.collection,
            container,
            source_revision: self.source_revision.get(),
        });
        Ok(())
    }
}

fn virtual_item_count(item_count: usize) -> windows_core::Result<u32> {
    let max_count = i32::MAX as usize + 1;
    if item_count > max_count {
        return Err(windows_core::Error::new(
            native::E_FAIL,
            "item count exceeds i32 index range",
        ));
    }
    item_count
        .try_into()
        .map_err(|_| windows_core::Error::new(native::E_FAIL, "item count exceeds u32"))
}

fn virtual_item_value(index: u32) -> windows_core::Result<IInspectable> {
    let index = i32::try_from(index)
        .map_err(|_| windows_core::Error::new(E_BOUNDS, "item index exceeds i32"))?;
    Ok(windows_reference::IReference::<i32>::from(index).into())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WinUiError {
    DuplicateObject(ObjectId),
    MissingObject(ObjectId),
    InvalidObject(ObjectId),
    InvalidRelation(ObjectId, RelationId),
    InvalidMutation(RelationId),
    InvalidEvent(ObjectId, EventId),
    StateMismatch(ObjectId),
    MissingContract(ObjectType, RelationId),
    IndexOverflow(usize),
    ChildNotFound(ObjectId),
    StillOwned(ObjectId),
    InvalidReplacement(ObjectId),
    InvalidDuration,
    DuplicateWindowRoot(ObjectId),
    UnknownTreeNode(usize),
    Native(windows_core::Error),
}

impl From<windows_core::Error> for WinUiError {
    fn from(value: windows_core::Error) -> Self {
        Self::Native(value)
    }
}

impl From<WinUiError> for windows_core::Error {
    fn from(value: WinUiError) -> Self {
        match value {
            WinUiError::Native(error) => error,
            error => Self::new(HRESULT(0x80004005_u32 as i32), format!("{error:?}")),
        }
    }
}

fn solid_color_brush(value: Color) -> Result<native::SolidColorBrush, WinUiError> {
    let brush = native::SolidColorBrush::new()?;
    brush.SetColor(native::Color {
        a: value.a,
        r: value.r,
        g: value.g,
        b: value.b,
    })?;
    Ok(brush)
}

fn to_native_color(value: Color) -> native::Color {
    native::Color {
        a: value.a,
        r: value.r,
        g: value.g,
        b: value.b,
    }
}

fn from_native_color(value: native::Color) -> Color {
    Color::argb(value.a, value.r, value.g, value.b)
}

fn navigation_view_display_mode(
    value: native::NavigationViewDisplayMode,
) -> NavigationViewDisplayMode {
    match value {
        native::NavigationViewDisplayMode::Minimal => NavigationViewDisplayMode::Minimal,
        native::NavigationViewDisplayMode::Compact => NavigationViewDisplayMode::Compact,
        native::NavigationViewDisplayMode::Expanded => NavigationViewDisplayMode::Expanded,
        _ => unreachable!(),
    }
}

fn teaching_tip_close_reason(value: native::TeachingTipCloseReason) -> TeachingTipCloseReason {
    match value {
        native::TeachingTipCloseReason::CloseButton => TeachingTipCloseReason::CloseButton,
        native::TeachingTipCloseReason::LightDismiss => TeachingTipCloseReason::LightDismiss,
        _ => TeachingTipCloseReason::Programmatic,
    }
}

pub(crate) fn validate_native_uri(value: &str) -> windows_core::Result<()> {
    native::Uri::CreateUri(value).map(drop)
}

struct NativeImageSource {
    value: native::ImageSource,
    state: Rc<ImageLoadState>,
    _opened: windows_core::EventRevoker,
    _failed: windows_core::EventRevoker,
}

struct ImageSubscription {
    property: PropertyId,
    image: Rc<NativeImageSource>,
    _callback: Option<Rc<dyn Fn(bool)>>,
}

struct ImageKey(ImageSourceValue);

impl PartialEq for ImageKey {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for ImageKey {}

impl std::hash::Hash for ImageKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::mem::discriminant(&self.0).hash(state);
        match &self.0 {
            ImageSourceValue::Uri(value) => value.hash(state),
            ImageSourceValue::Encoded(value) | ImageSourceValue::Svg(value) => {
                // Hash a bounded sample; equality compares the full bytes.
                let bytes = value.as_bytes();
                bytes.len().hash(state);
                for byte in bytes.iter().step_by(bytes.len() / 64 + 1) {
                    byte.hash(state);
                }
            }
        }
    }
}

impl GeneratedImage {
    fn invalidate_source_events(&self) {
        for event in [&self.image_opened, &self.image_failed] {
            let mut event = event.borrow_mut();
            event.revision = event.revision.wrapping_add(1);
        }
    }
}

#[derive(Default)]
struct ImageLoadState {
    result: Cell<Option<bool>>,
    subscribers: RefCell<Vec<Weak<dyn Fn(bool)>>>,
}

impl ImageLoadState {
    fn complete(&self, result: bool) {
        if self.result.get().is_none() {
            self.result.set(Some(result));
            let subscribers = std::mem::take(&mut *self.subscribers.borrow_mut());
            for subscriber in subscribers {
                if let Some(subscriber) = subscriber.upgrade() {
                    subscriber(result);
                }
            }
        }
    }

    fn subscribe(&self, callback: &Rc<dyn Fn(bool)>) -> Option<bool> {
        if self.result.get().is_none() {
            let mut subscribers = self.subscribers.borrow_mut();
            subscribers.retain(|subscriber| subscriber.strong_count() != 0);
            subscribers.push(Rc::downgrade(callback));
        }
        self.result.get()
    }
}

impl NativeImageSource {
    fn new(source: &ImageSourceValue) -> Result<Self, WinUiError> {
        let state = Rc::new(ImageLoadState::default());
        let opened = Rc::clone(&state);
        let failed = Rc::clone(&state);
        let svg = matches!(source, ImageSourceValue::Svg(_))
            || matches!(source, ImageSourceValue::Uri(uri)
                if uri.split(['?', '#']).next().unwrap().to_ascii_lowercase().ends_with(".svg"));
        let (value, opened, failed) = if svg {
            let image = native::SvgImageSource::new()?;
            let opened = image.Opened(move |_, _| opened.complete(true))?;
            let failed = image.OpenFailed(move |_, _| failed.complete(false))?;
            match source {
                ImageSourceValue::Uri(uri) => image.SetUriSource(&native::Uri::CreateUri(uri)?)?,
                ImageSourceValue::Svg(value) => {
                    let decode_image = image.clone();
                    load_encoded_image(value, move |stream| {
                        decode_image.SetSourceAsync(stream).map(drop)
                    })?;
                }
                ImageSourceValue::Encoded(_) => unreachable!(),
            }
            (image.cast()?, opened, failed)
        } else {
            let image = native::BitmapImage::new()?;
            let opened = image.ImageOpened(move |_, _| opened.complete(true))?;
            let failed = image.ImageFailed(move |_, _| failed.complete(false))?;
            match source {
                ImageSourceValue::Uri(uri) => image.SetUriSource(&native::Uri::CreateUri(uri)?)?,
                ImageSourceValue::Encoded(value) => {
                    let decode_image = image.clone();
                    load_encoded_image(value, move |stream| {
                        decode_image
                            .cast::<native::IBitmapSource>()?
                            .SetSourceAsync(stream)
                            .map(drop)
                    })?;
                }
                ImageSourceValue::Svg(_) => unreachable!(),
            }
            (image.cast()?, opened, failed)
        };
        Ok(Self {
            value,
            state,
            _opened: opened,
            _failed: failed,
        })
    }
}

fn flow_layout(value: &FlowLayout) -> Result<native::Layout, WinUiError> {
    Ok(native::NonVirtualizingLayout::compose(NativeFlowLayout { value: *value })?.cast()?)
}

implement_decl! {
    impl NativeFlowLayout as NativeFlowLayout_Impl: [INonVirtualizingLayoutOverrides]
}

/// `FlowLayout` as a composed `NonVirtualizingLayout`: every child is measured, so items always
/// sit at their natural width (clamped to the line), unlike `LinedFlowLayout`'s estimates.
struct NativeFlowLayout {
    value: FlowLayout,
}

impl NativeFlowLayout {
    fn pack(
        &self,
        context: Ref<native::NonVirtualizingLayoutContext>,
        width: f32,
        measure: Option<f32>,
    ) -> windows_core::Result<(
        Vec<native::UIElement>,
        Vec<(f64, f64)>,
        Vec<(f64, f64)>,
        (f64, f64),
    )> {
        let children = context
            .ok()?
            .cast::<native::INonVirtualizingLayoutContext>()?
            .Children()?;
        let count = children.Size()?;
        let mut elements = Vec::with_capacity(count as usize);
        let mut sizes = Vec::with_capacity(count as usize);
        for index in 0..count {
            let child = children.GetAt(index)?;
            if let Some(width) = measure {
                child.Measure(native::Size {
                    width,
                    height: f32::INFINITY,
                })?;
            }
            let desired = child.DesiredSize()?;
            sizes.push((f64::from(desired.width), f64::from(desired.height)));
            elements.push(child);
        }
        let (positions, total) = flow_pack(
            &sizes,
            f64::from(width),
            self.value.min_item_spacing,
            self.value.line_spacing,
            self.value.line_height,
        );
        Ok((elements, sizes, positions, total))
    }
}

impl INonVirtualizingLayoutOverrides_Impl for NativeFlowLayout_Impl {
    fn InitializeForContextCore(
        &self,
        _context: Ref<native::NonVirtualizingLayoutContext>,
    ) -> windows_core::Result<()> {
        Ok(())
    }

    fn UninitializeForContextCore(
        &self,
        _context: Ref<native::NonVirtualizingLayoutContext>,
    ) -> windows_core::Result<()> {
        Ok(())
    }

    fn MeasureOverride(
        &self,
        context: Ref<native::NonVirtualizingLayoutContext>,
        available: &native::Size,
    ) -> windows_core::Result<native::Size> {
        let (_, _, _, (width, height)) =
            self.pack(context, available.width, Some(available.width))?;
        Ok(native::Size {
            width: width as f32,
            height: height as f32,
        })
    }

    fn ArrangeOverride(
        &self,
        context: Ref<native::NonVirtualizingLayoutContext>,
        final_size: &native::Size,
    ) -> windows_core::Result<native::Size> {
        let (elements, sizes, positions, _) = self.pack(context, final_size.width, None)?;
        for ((element, (w, h)), (x, y)) in elements.iter().zip(sizes).zip(positions) {
            let w = w.min(f64::from(final_size.width).max(0.0));
            element.Arrange(native::Rect {
                x: x as f32,
                y: y as f32,
                width: w as f32,
                height: h as f32,
            })?;
        }
        Ok(*final_size)
    }
}

fn icon_element(
    value: &Icon,
    image_source: Option<&native::ImageSource>,
) -> Result<native::IconElement, WinUiError> {
    let foreground = value.foreground_brush();
    let icon: native::IconElement = match value.value() {
        IconValue::Symbol(value) => {
            let icon = new_icon("SymbolIcon", foreground, native::SymbolIcon::new)?;
            icon.SetSymbol(native_symbol(*value))?;
            icon.cast()?
        }
        IconValue::Font(value) => {
            let icon = new_icon("FontIcon", foreground, native::FontIcon::new)?;
            icon.SetGlyph(value)?;
            icon.cast()?
        }
        IconValue::Bitmap {
            uri,
            show_as_monochrome,
        } => {
            let icon = new_icon("BitmapIcon", foreground, native::BitmapIcon::new)?;
            icon.SetUriSource(&native::Uri::CreateUri(uri)?)?;
            icon.SetShowAsMonochrome(*show_as_monochrome)?;
            icon.cast()?
        }
        IconValue::Image(_) => {
            let icon = new_icon("ImageIcon", foreground, native::ImageIcon::new)?;
            icon.SetSource(image_source.unwrap())?;
            icon.cast()?
        }
        IconValue::Path(value) => {
            let icon = new_icon("PathIcon", foreground, native::PathIcon::new)?;
            icon.SetData(&parse_path_data(value)?)?;
            icon.cast()?
        }
    };
    if let Some(Brush::Solid(color)) = foreground {
        icon.SetForeground(&solid_color_brush(color)?)?;
    }
    Ok(icon)
}

/// An icon source is not in the visual tree, so a theme brush foreground is resolved when the icon
/// is applied and may not follow later theme changes, unlike an icon element's.
fn icon_source(
    value: &Icon,
    image_source: Option<&native::ImageSource>,
) -> Result<native::IconSource, WinUiError> {
    let foreground = value.foreground_brush();
    let icon: native::IconSource = match value.value() {
        IconValue::Symbol(value) => {
            let icon = new_icon(
                "SymbolIconSource",
                foreground,
                native::SymbolIconSource::new,
            )?;
            icon.SetSymbol(native_symbol(*value))?;
            icon.cast()?
        }
        IconValue::Font(value) => {
            let icon = new_icon("FontIconSource", foreground, native::FontIconSource::new)?;
            icon.SetGlyph(value)?;
            icon.cast()?
        }
        IconValue::Bitmap {
            uri,
            show_as_monochrome,
        } => {
            let icon = new_icon(
                "BitmapIconSource",
                foreground,
                native::BitmapIconSource::new,
            )?;
            icon.SetUriSource(&native::Uri::CreateUri(uri)?)?;
            icon.SetShowAsMonochrome(*show_as_monochrome)?;
            icon.cast()?
        }
        IconValue::Image(_) => {
            let icon = new_icon("ImageIconSource", foreground, native::ImageIconSource::new)?;
            icon.SetImageSource(image_source.unwrap())?;
            icon.cast()?
        }
        IconValue::Path(value) => {
            let icon = new_icon("PathIconSource", foreground, native::PathIconSource::new)?;
            icon.SetData(&parse_path_data(value)?)?;
            icon.cast()?
        }
    };
    if let Some(Brush::Solid(color)) = foreground {
        icon.SetForeground(&solid_color_brush(color)?)?;
    }
    Ok(icon)
}

/// Creates an icon element or icon source. A theme brush foreground is loaded from XAML as a
/// `{ThemeResource}` so that it follows the icon's theme, as menu swatches do.
fn new_icon<T: Interface>(
    kind: &str,
    foreground: Option<Brush>,
    new: fn() -> windows_core::Result<T>,
) -> Result<T, WinUiError> {
    if let Some(Brush::Theme(brush)) = foreground {
        Ok(native::XamlReader::Load(&themed_icon_xaml(kind, brush))?.cast()?)
    } else {
        Ok(new()?)
    }
}

pub(crate) fn themed_icon_xaml(kind: &str, brush: ThemeBrush) -> String {
    format!(
        "<{kind} xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' Foreground='{{ThemeResource {}}}'/>",
        brush.resource_key()
    )
}

fn load_encoded_image(
    value: &EncodedImage,
    load: impl FnOnce(&native::InMemoryRandomAccessStream) -> windows_core::Result<()> + Send + 'static,
) -> Result<(), WinUiError> {
    let stream = native::InMemoryRandomAccessStream::new()?;
    let output = stream.GetOutputStreamAt(0)?;
    let writer = native::DataWriter::CreateDataWriter(&output)?;
    writer.WriteBytes(value.as_bytes())?;
    let store = writer.StoreAsync()?;
    if let Err(error) = store.when(move |result| {
        let result = (|| {
            result?;
            writer.DetachStream()?;
            stream.Seek(0)?;
            load(&stream)
        })();
        if let Err(error) = result {
            report_error(error);
        }
    }) {
        return Err(error.into());
    }
    Ok(())
}

/// The element for a menu item's icon slot: its swatch if it has one, otherwise its icon. Image
/// icons are refused when the menu is declared; one that reaches here is left out.
pub(crate) fn menu_icon(
    icon: Option<&Icon>,
    swatch: Option<ThemeBrush>,
) -> windows_core::Result<Option<native::IconElement>> {
    match (swatch, icon) {
        (Some(brush), _) => menu_swatch(brush).map(Some),
        (None, Some(icon)) if !icon.is_image() => Ok(Some(icon_element(icon, None)?)),
        (None, _) => Ok(None),
    }
}

/// A menu item's round color swatch: a 10 px circle centered in the 16 px icon slot. It is loaded
/// from XAML so that the fill is a `{ThemeResource}` and follows the active theme.
pub(crate) fn menu_swatch(brush: ThemeBrush) -> windows_core::Result<native::IconElement> {
    native::XamlReader::Load(&menu_swatch_xaml(brush))?.cast()
}

pub(crate) fn menu_swatch_xaml(brush: ThemeBrush) -> String {
    format!(
        "<PathIcon xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' Data='M3,8 A5,5 0 1 1 13,8 A5,5 0 1 1 3,8 Z' Foreground='{{ThemeResource {}}}'/>",
        brush.resource_key()
    )
}

/// Gives a menu item its key as its UI Automation id, so tests can find it without its label.
fn set_menu_automation_id(item: &impl Interface, key: &Key) -> windows_core::Result<()> {
    match key.automation_text() {
        Some(id) => native::AutomationProperties::SetAutomationId(
            &item.cast::<native::DependencyObject>()?,
            &id,
        ),
        None => Ok(()),
    }
}

fn build_menu_items(
    items: &[MenuItem],
    output: &IVector<native::MenuFlyoutItemBase>,
    revokers: &mut Vec<windows_core::EventRevoker>,
    event_queue: &Rc<NativeEventQueue>,
    target: ObjectId,
    revision: u64,
) -> Result<(), WinUiError> {
    for entry in items {
        let item: native::MenuFlyoutItemBase = match entry {
            MenuItem::Item {
                key,
                label,
                enabled,
                icon,
                swatch,
            } => {
                let item = native::MenuFlyoutItem::new()?;
                item.SetText(label)?;
                set_menu_automation_id(&item, key)?;
                if let Some(icon) = menu_icon(icon.as_ref(), *swatch)? {
                    item.SetIcon(&icon)?;
                }
                item.cast::<native::IControl>()?.SetIsEnabled(*enabled)?;
                let clicked_key = key.clone();
                let clicked_queue = Rc::clone(event_queue);
                revokers.push(item.Click(move |_, _| {
                    clicked_queue.queue(
                        None,
                        Some(QueuedEvent {
                            object: target,
                            event: EventId::MenuItemInvoked,
                            revision,
                            payload: EventPayload::Key(clicked_key.clone()),
                            held: None,
                        }),
                    );
                    WinUiAdapter::schedule_event_wake(&clicked_queue);
                })?);
                item.cast()?
            }
            MenuItem::Separator { .. } => native::MenuFlyoutSeparator::new()?.cast()?,
            MenuItem::Submenu {
                key,
                label,
                enabled,
                icon,
                items,
            } => {
                let item = native::MenuFlyoutSubItem::new()?;
                item.SetText(label)?;
                set_menu_automation_id(&item, key)?;
                if let Some(icon) = menu_icon(icon.as_ref(), None)? {
                    item.SetIcon(&icon)?;
                }
                item.cast::<native::IControl>()?.SetIsEnabled(*enabled)?;
                build_menu_items(
                    items,
                    &item.Items()?,
                    revokers,
                    event_queue,
                    target,
                    revision,
                )?;
                item.cast()?
            }
        };
        output.Append(&item)?;
    }
    Ok(())
}

fn set_rich_text_blocks(
    target: &native::RichTextBlock,
    value: Option<&RichText>,
) -> Result<(), WinUiError> {
    build_rich_text_blocks(target, value).map(|_| ())
}

/// Replaces `target`'s blocks with `value`'s. A hyperlink navigates to its address, unless the
/// text has `RichText::on_link_click`: then it has no `NavigateUri`, and it is returned with its
/// address for the caller to handle its `Click` (`WinUiAdapter::set_rich_text`).
fn build_rich_text_blocks(
    target: &native::RichTextBlock,
    value: Option<&RichText>,
) -> Result<Vec<(native::Hyperlink, Rc<str>)>, WinUiError> {
    let blocks = target.Blocks()?;
    blocks.Clear()?;
    let mut links = Vec::new();
    let Some(value) = value else {
        return Ok(links);
    };
    let routed = value.on_link_click.is_some();
    let append_run =
        |inlines: &IVector<native::Inline>, value: &RichTextRun| -> Result<(), WinUiError> {
            let run = native::Run::new()?;
            run.SetText(&value.text)?;
            if value.is_bold {
                run.cast::<native::ITextElement>()?
                    .SetFontWeight(native::FontWeight { weight: 700 })?;
            }
            if value.is_italic {
                run.cast::<native::ITextElement>()?
                    .SetFontStyle(native::FontStyle::Italic)?;
            }
            if let Some(family) = &value.font_family {
                run.cast::<native::ITextElement>()?
                    .SetFontFamily(&native::FontFamily::CreateInstanceWithName(family)?)?;
            }
            let run: native::Inline = run.cast()?;
            inlines.Append(&run)?;
            Ok(())
        };
    for paragraph in value.paragraphs.iter() {
        let native_paragraph = native::Paragraph::new()?;
        let inlines = native_paragraph.Inlines()?;
        for inline in &paragraph.inlines {
            match inline {
                RichTextInline::Run(value) => append_run(&inlines, value)?,
                RichTextInline::Hyperlink(value) => {
                    let hyperlink = native::Hyperlink::new()?;
                    if routed {
                        links.push((hyperlink.clone(), Rc::from(value.uri.as_str())));
                    } else {
                        hyperlink.SetNavigateUri(&native::Uri::CreateUri(&value.uri)?)?;
                    }
                    let hyperlink_inlines = hyperlink.cast::<native::ISpan>()?.Inlines()?;
                    append_run(&hyperlink_inlines, &RichTextRun::plain(&value.text))?;
                    let hyperlink: native::Inline = hyperlink.cast()?;
                    inlines.Append(&hyperlink)?;
                }
                RichTextInline::LineBreak => {
                    let line_break: native::Inline = native::LineBreak::new()?.cast()?;
                    inlines.Append(&line_break)?;
                }
            }
        }
        let native_paragraph: native::Block = native_paragraph.cast()?;
        blocks.Append(&native_paragraph)?;
    }
    Ok(links)
}

/// Tells `target`'s rich text that its hyperlink to `uri` was clicked (`RichText::on_link_click`).
/// The text's current callback answers: the blocks are built again whenever it changes.
fn queue_link_click(event_queue: &Rc<NativeEventQueue>, target: ObjectId, uri: &Rc<str>) {
    event_queue.queue(
        None,
        Some(QueuedEvent {
            object: target,
            event: EventId::LinkClick,
            revision: 0,
            payload: EventPayload::String(Rc::clone(uri)),
            held: None,
        }),
    );
}

impl WinUiAdapter {
    /// Sets RichTextBlock `object`'s text (`None`: clears it). With `RichText::on_link_click`,
    /// each hyperlink's `Click` queues a `LinkClick` for the text's callback, kept until the text
    /// is set again or the object goes.
    fn set_rich_text(
        &mut self,
        object: ObjectId,
        value: Option<&RichText>,
    ) -> Result<(), WinUiError> {
        self.rich_text_links.remove(&object);
        let target: native::RichTextBlock = self.ui_element(object)?.cast()?;
        let links = build_rich_text_blocks(&target, value)?;
        let Some(callback) = value.and_then(|value| value.on_link_click.clone()) else {
            return Ok(());
        };
        let mut revokers = Vec::with_capacity(links.len());
        for (hyperlink, uri) in links {
            let queue = Rc::clone(&self.event_queue);
            revokers.push(hyperlink.Click(move |_, _| queue_link_click(&queue, object, &uri))?);
        }
        self.rich_text_links.insert(
            object,
            NativeRichTextLinks {
                callback,
                _revokers: revokers,
            },
        );
        Ok(())
    }
}

fn parse_path_data(value: &str) -> Result<native::Geometry, WinUiError> {
    let type_name = native::TypeName {
        name: "Microsoft.UI.Xaml.Media.Geometry".into(),
        kind: native::TypeKind::Metadata,
    };
    let value = windows_reference::IReference::<HSTRING>::from(value);
    Ok(native::XamlBindingHelper::ConvertValue(&type_name, &value)?.cast()?)
}

fn set_opacity_transition(
    element: &native::UIElement,
    duration: Option<Duration>,
) -> Result<(), WinUiError> {
    let Some(duration) = duration else {
        return element
            .SetOpacityTransition(None::<&native::ScalarTransition>)
            .map_err(Into::into);
    };
    let duration = TimeSpan::try_from(duration).map_err(|_| WinUiError::InvalidDuration)?;
    let transition = native::ScalarTransition::new()?;
    transition.SetDuration(duration)?;
    element.SetOpacityTransition(&transition)?;
    Ok(())
}

fn set_implicit_scale(element: &native::UIElement, value: f64) -> Result<(), WinUiError> {
    let framework = element.cast::<native::IFrameworkElement>()?;
    element.SetCenterPoint(native::Vector3 {
        x: framework.ActualWidth()? as f32 / 2.0,
        y: framework.ActualHeight()? as f32 / 2.0,
        z: 0.0,
    })?;
    let value = value as f32;
    element.SetScale(native::Vector3 {
        x: value,
        y: value,
        z: 1.0,
    })?;
    Ok(())
}

fn set_translation_transition(
    element: &native::UIElement,
    duration: Option<Duration>,
) -> Result<(), WinUiError> {
    let transition = vector_transition(duration)?;
    element.SetTranslationTransition(transition.as_ref())?;
    Ok(())
}

fn vector_transition(
    duration: Option<Duration>,
) -> Result<Option<native::Vector3Transition>, WinUiError> {
    let Some(duration) = duration else {
        return Ok(None);
    };
    let duration = TimeSpan::try_from(duration).map_err(|_| WinUiError::InvalidDuration)?;
    let transition = native::Vector3Transition::new()?;
    transition.SetDuration(duration)?;
    Ok(Some(transition))
}

fn set_scale_transition(
    element: &native::UIElement,
    duration: Option<Duration>,
) -> Result<(), WinUiError> {
    let transition = vector_transition(duration)?;
    element.SetScaleTransition(transition.as_ref())?;
    Ok(())
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct NativeStyleState {
    base: Option<ButtonStyle>,
    brushes: BTreeMap<PropertyId, ThemeBrush>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct NativeStyleKey {
    kind: ObjectType,
    base: Option<ButtonStyle>,
    brushes: Vec<(PropertyId, ThemeBrush)>,
}

fn button_style_resource(style: ButtonStyle) -> &'static str {
    match style {
        ButtonStyle::Default => unreachable!("default button style has no resource"),
        ButtonStyle::Accent => "AccentButtonStyle",
        ButtonStyle::Subtle => "SubtleButtonStyle",
        ButtonStyle::TextLink => "TextBlockButtonStyle",
    }
}

/// The key of the style a type's implicit style is based on, by WinUI's naming
/// (`DefaultButtonStyle`, `DefaultTextBoxStyle`; `DefaultTextBlockStyle` is the reactor's own, see
/// `register_text_block_font`).
fn default_style_resource(target: &str) -> String {
    format!("Default{target}Style")
}

/// A Style for `target`, based on resource `based_on`, whose setters (property, brush resource
/// key) follow the theme.
fn theme_style_xaml<'a>(
    target: &str,
    based_on: Option<&str>,
    setters: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> String {
    let based_on = based_on
        .map(|resource| format!(" BasedOn='{{StaticResource {resource}}}'"))
        .unwrap_or_default();
    let mut xaml = format!(
        "<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' \
         TargetType='{target}'{based_on}>"
    );
    for (property, resource) in setters {
        xaml.push_str(&format!(
            "<Setter Property='{property}' Value='{{ThemeResource {resource}}}'/>"
        ));
    }
    xaml.push_str("</Style>");
    xaml
}

fn integration_error(error: windows_core::Error) -> IntegrationError {
    IntegrationError::Native(error.code().0)
}

/// `EnsureCoreWebView2Async`, in `environment` (a `CoreWebView2Environment`) when the request
/// named one.
fn ensure_core_web_view2(
    control: &native::WebView2,
    environment: Option<&windows_core::IUnknown>,
) -> windows_core::Result<windows_future::IAsyncAction> {
    match environment {
        None => control.EnsureCoreWebView2Async(),
        Some(environment) => control
            .cast::<native::IWebView22>()?
            .EnsureCoreWebView2WithEnvironmentAsync(
                &environment.cast::<native::CoreWebView2Environment>()?,
            ),
    }
}

/// Starts `object`'s core (`control`) in `environment`: plainly (`ensure_core_web_view2`), or,
/// when its accelerator keys were requested (`keys` has it), in their proxy of `environment`, or
/// of the default environment made here when there is none (`webview_keys`). The proxy, and the
/// default environment, are made once for the view's keys: a later start while their entry lasts
/// (`Loaded` again before the core started) reuses them, and one that finds the default
/// environment still being created leaves the start to its completion. A failed start fails keys
/// not yet connected (`ensure_webview_core` for a synchronous failure, `CoreWebView2Initialized`
/// for a later one), which drops their entry with its proxy, so the next request's start makes a
/// new environment and proxy. What starts the core is kept in its initialization; an error
/// completes it. If the keys can't be routed, their requests complete with the error and the
/// core starts plainly.
fn start_webview_core(
    control: &native::WebView2,
    object: ObjectId,
    environment: Option<&windows_core::IUnknown>,
    initializations: &Rc<RefCell<HashMap<ObjectId, WebViewInitialization>>>,
    keys: &Rc<RefCell<HashMap<ObjectId, WebViewKeys>>>,
) {
    /// How the core starts.
    enum Start<'a> {
        /// In `environment`, without the keys.
        Plain,
        /// In the keys' proxy, made by an earlier start.
        Proxied(windows_core::IUnknown),
        /// In a proxy, made now, of the app's environment.
        Proxy(&'a windows_core::IUnknown),
        /// In a proxy of the default environment, created now.
        Default,
        /// Not here: the default environment is being created, and its completion starts it.
        Waiting,
    }
    let start = {
        let mut keys = keys.borrow_mut();
        match keys.get_mut(&object) {
            None => Start::Plain,
            Some(entry) => {
                if let WebViewKeysEnvironment::Made(proxy) = &entry.environment {
                    Start::Proxied(proxy.clone())
                } else if matches!(entry.environment, WebViewKeysEnvironment::Creating) {
                    Start::Waiting
                } else if let Some(environment) = environment {
                    Start::Proxy(environment)
                } else {
                    entry.environment = WebViewKeysEnvironment::Creating;
                    Start::Default
                }
            }
        }
    };
    match start {
        Start::Plain => ensure_webview_core(control, object, environment, initializations, keys),
        Start::Proxied(proxy) => {
            ensure_webview_core(control, object, Some(&proxy), initializations, keys)
        }
        Start::Proxy(environment) => {
            start_in_proxy(control, object, environment, initializations, keys);
        }
        Start::Default => match start_default_environment(control, object, initializations, keys) {
            Ok(operation) => {
                if let Ok(operation) = operation.cast::<IInspectable>() {
                    keep_webview_start(initializations, object, operation);
                }
            }
            Err(error) => {
                fail_webview_keys(keys, object, integration_error(error));
                ensure_webview_core(control, object, None, initializations, keys);
            }
        },
        Start::Waiting => {}
    }
}

/// `EnsureCoreWebView2Async` (`ensure_core_web_view2`) for `object`, its action kept in the
/// initialization. An error completes the initialization, and fails `object`'s keys if they
/// aren't connected: no controller reaches them from a start that failed, and no
/// `CoreWebView2Initialized` may come to fail them, so their requests would wait.
fn ensure_webview_core(
    control: &native::WebView2,
    object: ObjectId,
    environment: Option<&windows_core::IUnknown>,
    initializations: &Rc<RefCell<HashMap<ObjectId, WebViewInitialization>>>,
    keys: &Rc<RefCell<HashMap<ObjectId, WebViewKeys>>>,
) {
    match ensure_core_web_view2(control, environment) {
        Ok(action) => keep_webview_start(initializations, object, action.into()),
        Err(error) => {
            let error = integration_error(error);
            let unconnected = keys
                .borrow()
                .get(&object)
                .is_some_and(|entry| entry.pressed.is_none());
            if unconnected {
                fail_webview_keys(keys, object, error);
            }
            complete_webview_initialization(initializations, object, Err(error));
        }
    }
}

/// Keeps what starts `object`'s core (`action`) in its initialization.
fn keep_webview_start(
    initializations: &Rc<RefCell<HashMap<ObjectId, WebViewInitialization>>>,
    object: ObjectId,
    action: IInspectable,
) {
    if let Some(initialization) = initializations.borrow_mut().get_mut(&object) {
        initialization._action = Some(action);
    }
}

/// Starts `object`'s core in a proxy of `environment` whose controllers connect its keys, kept as
/// the keys' environment for later starts. Plainly in `environment` if the keys are gone (they
/// failed meanwhile) or the proxy can't be made (the keys then fail).
fn start_in_proxy(
    control: &native::WebView2,
    object: ObjectId,
    environment: &windows_core::IUnknown,
    initializations: &Rc<RefCell<HashMap<ObjectId, WebViewInitialization>>>,
    keys: &Rc<RefCell<HashMap<ObjectId, WebViewKeys>>>,
) {
    if !keys.borrow().contains_key(&object) {
        ensure_webview_core(control, object, Some(environment), initializations, keys);
        return;
    }
    // Weak: the keys keep the proxy, which keeps its observer.
    let observer: webview_keys::ControllerObserver = {
        let keys = Rc::downgrade(keys);
        Rc::new(move |controller| {
            if let Some(keys) = keys.upgrade() {
                connect_webview_keys(&keys, object, controller);
            }
        })
    };
    match webview_keys::proxy_environment(environment, observer) {
        Ok(proxy) => {
            // What this replaces is `Unmade` or `Creating`: nothing to drop.
            if let Some(entry) = keys.borrow_mut().get_mut(&object) {
                entry.environment = WebViewKeysEnvironment::Made(proxy.clone());
            }
            ensure_webview_core(control, object, Some(&proxy), initializations, keys);
        }
        Err(error) => {
            fail_webview_keys(keys, object, integration_error(error));
            ensure_webview_core(control, object, Some(environment), initializations, keys);
        }
    }
}

/// Creates the default environment for `object`'s keys, then starts its core in a proxy of it
/// (`start_in_proxy`); if it can't be made, the keys fail and the core starts plainly.
fn start_default_environment(
    control: &native::WebView2,
    object: ObjectId,
    initializations: &Rc<RefCell<HashMap<ObjectId, WebViewInitialization>>>,
    keys: &Rc<RefCell<HashMap<ObjectId, WebViewKeys>>>,
) -> windows_core::Result<windows_future::IAsyncOperation<native::CoreWebView2Environment>> {
    let operation = webview_keys::create_default_environment()?;
    // WebView2 completes its operations on the thread that started them, this UI thread, which
    // made these `Rc`s. A completion on any other thread can reach none of them, so it starts
    // nothing and reports nothing: the view's initialization, and its keys, then wait until the
    // view is released, which completes their requests with `Unavailable`. (Nothing safer is in
    // reach from there: the state it would fail is this thread's.)
    let on_thread = webview_keys::ThreadBound::new((
        control.clone(),
        Rc::clone(initializations),
        Rc::clone(keys),
    ));
    let handler = windows_future::AsyncOperationCompletedHandler::new(
        move |made: Ref<windows_future::IAsyncOperation<native::CoreWebView2Environment>>,
              status: windows_future::AsyncStatus| {
            let Some((control, initializations, keys)) = on_thread.get() else {
                return Ok(());
            };
            // A view released meanwhile (its initialization dropped with it) starts nothing.
            if !initializations.borrow().contains_key(&object) {
                return Ok(());
            }
            let made = match (made.as_ref(), status) {
                (Some(made), windows_future::AsyncStatus::Completed) => {
                    made.GetResults().map(windows_core::IUnknown::from)
                }
                (Some(made), _) => Err(made
                    .ErrorCode()
                    .map_or_else(Into::into, windows_core::Error::from)),
                (None, _) => Err(windows_core::Error::empty()),
            };
            match made {
                Ok(environment) => {
                    start_in_proxy(control, object, &environment, initializations, keys);
                }
                Err(error) => {
                    fail_webview_keys(keys, object, integration_error(error));
                    ensure_webview_core(control, object, None, initializations, keys);
                }
            }
            Ok(())
        },
    );
    operation.SetCompleted(&handler)?;
    Ok(operation)
}

/// Subscribes `controller`'s `AcceleratorKeyPressed` for `object`'s keys (replacing an earlier
/// controller's, after its browser process failed) and completes their requests. Nothing for a
/// view whose keys are gone (released, or failed).
fn connect_webview_keys(
    keys: &Rc<RefCell<HashMap<ObjectId, WebViewKeys>>>,
    object: ObjectId,
    controller: &native::CoreWebView2CompositionController,
) {
    let Some(on_key) = keys
        .borrow()
        .get(&object)
        .map(|keys| Rc::clone(&keys.on_key))
    else {
        return;
    };
    let pressed = controller
        .cast::<native::ICoreWebView2Controller>()
        .and_then(|controller| {
            controller.AcceleratorKeyPressed(move |_, args| {
                if let Some(args) = args.as_ref() {
                    webview_keys::press(&on_key, args);
                }
            })
        });
    match pressed {
        Ok(pressed) => {
            // Taken out, so the earlier subscription is revoked and the requests complete with
            // the map released.
            let (earlier, completions) = match keys.borrow_mut().get_mut(&object) {
                Some(entry) => (
                    entry.pressed.replace(pressed),
                    std::mem::take(&mut entry.completions),
                ),
                None => (Some(pressed), Vec::new()),
            };
            drop(earlier);
            complete_webview_keys(completions, &Ok(()));
        }
        Err(error) => fail_webview_keys(keys, object, integration_error(error)),
    }
}

/// `object`'s keys can't be routed: they are dropped, and their requests complete with `error`.
/// The core then starts, or goes on, without them.
fn fail_webview_keys(
    keys: &Rc<RefCell<HashMap<ObjectId, WebViewKeys>>>,
    object: ObjectId,
    error: IntegrationError,
) {
    let removed = keys.borrow_mut().remove(&object);
    if let Some(entry) = removed {
        complete_webview_keys(entry.completions, &Err(error));
    }
}

fn complete_webview_initialization(
    initializations: &Rc<RefCell<HashMap<ObjectId, WebViewInitialization>>>,
    object: ObjectId,
    result: Result<windows_core::IUnknown, IntegrationError>,
) {
    // Taken out first: a completion is the app's code.
    let removed = initializations.borrow_mut().remove(&object);
    if let Some(initialization) = removed {
        for completion in initialization.completions {
            completion.call(result.clone());
        }
    }
}

fn xaml_scale(element: &native::UIElement) -> windows_core::Result<f64> {
    match element.XamlRoot() {
        Ok(root) => root.RasterizationScale(),
        Err(error) if error.code().is_ok() => Ok(1.0),
        Err(error) => Err(error),
    }
}

fn observe_xaml_scale(
    element: &native::UIElement,
    changed: &Rc<RefCell<Option<windows_core::EventRevoker>>>,
    errors: &Rc<NativeEventQueue>,
    callback: Callback<f64>,
) -> windows_core::Result<()> {
    let root = match element.XamlRoot() {
        Ok(root) => root,
        Err(error) if error.code().is_ok() => return Ok(()),
        Err(error) => return Err(error),
    };
    callback.call(root.RasterizationScale()?);
    let callback_root = callback;
    let callback_errors = Rc::clone(errors);
    changed.replace(Some(root.Changed(move |sender, _| {
        let result = sender
            .as_ref()
            .ok_or_else(windows_core::Error::empty)
            .and_then(|sender| sender.RasterizationScale());
        match result {
            Ok(scale) => callback_root.call(scale),
            Err(error) => callback_errors.errors.borrow_mut().push_back(error.into()),
        }
    })?));
    Ok(())
}

/// The template part name of the ScrollViewer that scrolls a NavigationView's menu items.
const MENU_SCROLLER: &str = "MenuItemsScrollViewer";

/// The ScrollViewer scrolling `root`'s menu items, once the NavigationView's template has applied.
fn find_menu_scroller(root: &native::DependencyObject) -> Option<native::ScrollViewer> {
    let count = native::VisualTreeHelper::GetChildrenCount(root).ok()?;
    for index in 0..count {
        let child = native::VisualTreeHelper::GetChild(root, index).ok()?;
        if let Ok(scroller) = child.cast::<native::ScrollViewer>()
            && child
                .cast::<native::IFrameworkElement>()
                .and_then(|element| element.Name())
                .is_ok_and(|name| name == MENU_SCROLLER)
        {
            return Some(scroller);
        }
        if let Some(found) = find_menu_scroller(&child) {
            return Some(found);
        }
    }
    None
}

/// Reports the menu scroller's offset to `callback` now and after every change of its view, once
/// `root` has a scroller. Does nothing while one is already observed or the template has not applied.
fn observe_menu_scroll(
    root: &native::DependencyObject,
    view: &Rc<RefCell<Option<windows_core::EventRevoker>>>,
    callback: &Callback<f64>,
) -> windows_core::Result<()> {
    if view.borrow().is_some() {
        return Ok(());
    }
    let Some(scroller) = find_menu_scroller(root) else {
        return Ok(());
    };
    callback.call(scroller.VerticalOffset()?);
    let callback = callback.clone();
    let revoker = scroller.ViewChanged({
        let scroller = scroller.clone();
        move |_, _| {
            if let Ok(offset) = scroller.VerticalOffset() {
                callback.call(offset);
            }
        }
    })?;
    view.replace(Some(revoker));
    Ok(())
}

/// The first ScrollViewer under `root` (a ListView's own, from its template).
fn find_scroller(root: &native::DependencyObject) -> Option<native::ScrollViewer> {
    let count = native::VisualTreeHelper::GetChildrenCount(root).ok()?;
    for index in 0..count {
        let child = native::VisualTreeHelper::GetChild(root, index).ok()?;
        if let Ok(scroller) = child.cast::<native::ScrollViewer>() {
            return Some(scroller);
        }
        if let Some(found) = find_scroller(&child) {
            return Some(found);
        }
    }
    None
}

/// The ItemsStackPanel under `root` (a ListView's items panel), as its element and its interface.
fn find_items_stack_panel(
    root: &native::DependencyObject,
) -> Option<(native::DependencyObject, IItemsStackPanel)> {
    let count = native::VisualTreeHelper::GetChildrenCount(root).ok()?;
    for index in 0..count {
        let child = native::VisualTreeHelper::GetChild(root, index).ok()?;
        if let Ok(panel) = child.cast::<IItemsStackPanel>() {
            return Some((child, panel));
        }
        if let Some(found) = find_items_stack_panel(&child) {
            return Some(found);
        }
    }
    None
}

/// The panel's first and last visible item indices; None while it shows no item (-1).
fn visible_range(panel: &IItemsStackPanel) -> Option<(usize, usize)> {
    let get = |f: unsafe extern "system" fn(*mut core::ffi::c_void, *mut i32) -> HRESULT| {
        let mut value = -1;
        // SAFETY: a getter of `panel`'s own vtable, given its pointer and an out slot.
        unsafe { f(Interface::as_raw(panel), &mut value) }
            .ok()
            .ok()
            .and_then(|()| usize::try_from(value).ok())
    };
    let vtable = Interface::vtable(panel);
    Some((
        get(vtable.FirstVisibleIndex)?,
        get(vtable.LastVisibleIndex)?,
    ))
}

/// Reports the list's visible range to `callback` now and after every scroll or resize of its
/// items panel, once `root` has a scroller and an items panel. Does nothing while they are already
/// observed or not there yet.
fn observe_visible_range(
    root: &native::DependencyObject,
    view: &Rc<RefCell<Option<VisibleRangeRevokers>>>,
    callback: &Callback<(usize, usize)>,
) -> windows_core::Result<()> {
    if view.borrow().is_some() {
        return Ok(());
    }
    let (Some(scroller), Some((element, panel))) =
        (find_scroller(root), find_items_stack_panel(root))
    else {
        return Ok(());
    };
    if let Some(range) = visible_range(&panel) {
        callback.call(range);
    }
    let report = {
        let callback = callback.clone();
        move || {
            if let Some(range) = visible_range(&panel) {
                callback.call(range);
            }
        }
    };
    let on_view = report.clone();
    let view_revoker = scroller.ViewChanged(move |_, _| on_view())?;
    let panel_size = element
        .cast::<native::IFrameworkElement>()?
        .SizeChanged(move |_, _| report())?;
    view.replace(Some(VisibleRangeRevokers {
        _view: view_revoker,
        _panel_size: panel_size,
    }));
    Ok(())
}

pub struct WinUiAdapter {
    handles: HashMap<ObjectId, Handle>,
    image_subscriptions: HashMap<ObjectId, ImageSubscription>,
    images: HashMap<ImageKey, Weak<NativeImageSource>>,
    released_images: Vec<Rc<NativeImageSource>>,
    owners: HashMap<ObjectId, (ObjectId, RelationId)>,
    tree_template: Option<native::DataTemplate>,
    list_template: Option<native::DataTemplate>,
    data_content_key: HSTRING,
    data_text_key: HSTRING,
    event_queue: Rc<NativeEventQueue>,
    retirements: HashMap<ObjectId, NativeRetirement>,
    virtual_items: HashMap<ObjectId, NativeVirtualItems>,
    observations: HashMap<(ObjectId, u64), ObservationSubscription>,
    webview_initializations: Rc<RefCell<HashMap<ObjectId, WebViewInitialization>>>,
    /// WebView2s whose accelerator keys are routed (`ElementRef<WebView2>::request_accelerator_keys`).
    webview_keys: Rc<RefCell<HashMap<ObjectId, WebViewKeys>>>,
    windows: Rc<RefCell<Vec<Weak<NativeWindowState>>>>,
    window_title_bar: Option<(ObjectId, WindowTitleBarHeight)>,
    tooltips: HashMap<ObjectId, (ObjectId, TooltipPlacement)>,
    tooltip_owners: HashMap<ObjectId, ObjectId>,
    flyouts: HashMap<ObjectId, (native::Flyout, ObjectId, FlyoutPlacement)>,
    flyout_owners: HashMap<ObjectId, ObjectId>,
    /// A Border flyout's `Closed` subscription (`ElementRef<Border>::request_show_flyout_then`).
    flyout_closed: HashMap<ObjectId, windows_core::EventRevoker>,
    menus: HashMap<ObjectId, NativeMenu>,
    /// RichTextBlocks whose hyperlinks report their clicks (`RichText::on_link_click`).
    rich_text_links: HashMap<ObjectId, NativeRichTextLinks>,
    command_bar_flyouts: HashMap<ObjectId, NativeCommandBarFlyout>,
    content_dialogs: HashMap<ObjectId, ObjectId>,
    content_dialog_owners: HashMap<ObjectId, ObjectId>,
    resource_override_keys: HashMap<ObjectId, HashSet<String>>,
    style_states: HashMap<ObjectId, NativeStyleState>,
    /// Each ComboBox's `Loaded` and `SizeChanged` handlers, which keep its drop-down inside the
    /// window (`keep_drop_down_in_window`).
    combo_box_drop_downs:
        HashMap<ObjectId, (windows_core::EventRevoker, windows_core::EventRevoker)>,
    /// Each AutoSuggestBox's `Loaded` and `SizeChanged` handlers, which hook its suggestion popup
    /// so the box's bounds stay its text field's while the list is closed
    /// (`keep_closed_suggestions_out_of_bounds`).
    suggestion_popups: HashMap<ObjectId, (windows_core::EventRevoker, windows_core::EventRevoker)>,
    /// Each AutoSuggestBox's `Loaded` and `SizeChanged` handlers, which hook its text field once
    /// the templates have applied (`keep_clear_button_shown`).
    clear_buttons: HashMap<ObjectId, (windows_core::EventRevoker, windows_core::EventRevoker)>,
    style_cache: HashMap<NativeStyleKey, native::Style>,
    pending_focus_states: Rc<RefCell<HashMap<ObjectId, ElementFocusState>>>,
    tree_node_texts: Rc<RefCell<HashMap<usize, Rc<str>>>>,
    data_items: Rc<RefCell<HashMap<usize, ObjectId>>>,
    /// The container each ListView item was last prepared in, by item identity.
    list_hosts: Rc<RefCell<ListHosts<native::DependencyObject>>>,
    /// `DataItem`s whose content waits for a container (`Mutation::DeferContent`): the ListView
    /// asks for it as it prepares one for the item.
    deferred_content: Rc<RefCell<WaitingContent<ObjectId>>>,
    container_resources: Rc<RefCell<ContainerResources>>,
    /// ListViews and GridViews whose `SelectedIndex` is set: the reconciler sets it again after
    /// their items change, so the selection changes WinUI raises meanwhile are not reported.
    controlled_index_selectors: HashSet<ObjectId>,
}

/// The resource overrides that `DataItem`s request for their ListView item containers.
#[derive(Default)]
struct ContainerResources {
    items: HashMap<ObjectId, ResourceOverrides>,
    /// Every key ever requested, so a recycled container drops the previous item's overrides.
    keys: HashSet<String>,
}

struct NativeRetirement {
    nodes: Vec<ObjectId>,
    parent: ObjectId,
    relation: RelationId,
    timer: native::DispatcherQueueTimer,
    _tick: windows_core::EventRevoker,
}

impl Default for WinUiAdapter {
    fn default() -> Self {
        Self {
            handles: HashMap::new(),
            image_subscriptions: HashMap::new(),
            images: HashMap::new(),
            released_images: Vec::new(),
            owners: HashMap::new(),
            tree_template: None,
            list_template: None,
            data_content_key: HSTRING::from("Content"),
            data_text_key: HSTRING::from("Text"),
            event_queue: Rc::new(NativeEventQueue::default()),
            retirements: HashMap::new(),
            virtual_items: HashMap::new(),
            observations: HashMap::new(),
            webview_initializations: Rc::new(RefCell::new(HashMap::new())),
            webview_keys: Rc::new(RefCell::new(HashMap::new())),
            windows: Rc::new(RefCell::new(Vec::new())),
            window_title_bar: None,
            tooltips: HashMap::new(),
            tooltip_owners: HashMap::new(),
            flyouts: HashMap::new(),
            flyout_owners: HashMap::new(),
            flyout_closed: HashMap::new(),
            menus: HashMap::new(),
            rich_text_links: HashMap::new(),
            command_bar_flyouts: HashMap::new(),
            content_dialogs: HashMap::new(),
            content_dialog_owners: HashMap::new(),
            resource_override_keys: HashMap::new(),
            style_states: HashMap::new(),
            combo_box_drop_downs: HashMap::new(),
            suggestion_popups: HashMap::new(),
            clear_buttons: HashMap::new(),
            style_cache: HashMap::new(),
            pending_focus_states: Rc::new(RefCell::new(HashMap::new())),
            tree_node_texts: Rc::new(RefCell::new(HashMap::new())),
            data_items: Rc::new(RefCell::new(HashMap::new())),
            list_hosts: Rc::new(RefCell::new(ListHosts::default())),
            deferred_content: Rc::new(RefCell::new(WaitingContent::default())),
            container_resources: Rc::new(RefCell::new(ContainerResources::default())),
            controlled_index_selectors: HashSet::new(),
        }
    }
}

impl Drop for WinUiAdapter {
    fn drop(&mut self) {
        for retirement in self.retirements.values() {
            _ = retirement.timer.Stop();
        }
        self.retirements.clear();
        self.event_queue.content_dialogs.borrow_mut().reset();
        self.event_queue.events.borrow_mut().clear();
        self.observations.clear();
        for target in self.menus.keys().copied().collect::<Vec<_>>() {
            _ = self.set_menu(target, None, 0);
        }
        for target in self.command_bar_flyouts.keys().copied().collect::<Vec<_>>() {
            _ = self.set_command_bar_flyout(target, None, 0);
        }
        self.flyout_closed.clear();
        for (target, (flyout, _, _)) in self.flyouts.drain() {
            _ = flyout.SetContent(None::<&native::UIElement>);
            match self.handles.get(&target) {
                Some(Handle::Generated(GeneratedHandle::Button(control))) => {
                    _ = control.value.SetFlyout(None::<&native::FlyoutBase>);
                }
                Some(Handle::Generated(GeneratedHandle::SplitButton(control))) => {
                    _ = control.value.SetFlyout(None::<&native::FlyoutBase>);
                }
                _ => {}
            }
        }
        self.flyout_owners.clear();
        // Taken out first: a completion is the app's code.
        let initializations = std::mem::take(&mut *self.webview_initializations.borrow_mut());
        for initialization in initializations.into_values() {
            for completion in initialization.completions {
                completion.call(Err(IntegrationError::Unavailable));
            }
        }
        let keys = std::mem::take(&mut *self.webview_keys.borrow_mut());
        for keys in keys.into_values() {
            complete_webview_keys(keys.completions, &Err(IntegrationError::Unavailable));
        }
    }
}

/// Advanced native window handle.
///
/// Clones share the native window but not the `Closed` registration. The registration belongs to
/// the handle passed to [`NativeWindow::set_closed`] and is revoked when that handle is dropped or
/// registers a replacement.
pub struct NativeWindow {
    state: Rc<NativeWindowState>,
    actual_theme_changed: Option<windows_core::EventRevoker>,
    closed: Option<windows_core::EventRevoker>,
    published_title: bool,
    published_visuals: bool,
    size_changed: Option<windows_core::EventRevoker>,
    placement_changed: Option<windows_core::EventRevoker>,
    visuals: WindowVisuals,
}

struct NativeWindowState {
    window: native::Window,
    root: ObjectId,
    root_element: native::FrameworkElement,
    surface: native::Border,
    background_style: native::Style,
    title_bar: Cell<Option<(ObjectId, WindowTitleBarHeight)>>,
    /// WinAppSDK draws this window's title bar: content has been extended into it, and the title
    /// bar keeps `Legacy` (`title_bar_theme`). Deliberately not reset when the title bar is
    /// cleared: nothing showed that WinAppSDK stops drawing it then, so `Legacy` stays to be safe.
    /// Okojo never clears a window's title bar while the window is open (its `src/ui/chrome.rs`,
    /// `closing_window_view`).
    draws_title_bar: Cell<bool>,
    shown: Cell<bool>,
    closed: Cell<bool>,
    maximize_on_first_show: Cell<bool>,
    placement_callback: RefCell<Option<Rc<dyn Fn(WindowPlacement)>>>,
    last_placement: Cell<Option<WindowPlacement>>,
}

impl NativeWindowState {
    fn observe_placement(&self) -> windows_core::Result<()> {
        if !self.shown.get() || self.closed.get() {
            return Ok(());
        }
        let Some(callback) = self.placement_callback.borrow().clone() else {
            return Ok(());
        };
        let mut hwnd = std::ptr::null_mut();
        unsafe {
            self.window
                .cast::<native::IWindowNative>()?
                .WindowHandle(&mut hwnd)
                .ok()?;
        }
        if let Some(placement) = window_placement::read_placement(hwnd.cast())?
            && self.last_placement.replace(Some(placement)) != Some(placement)
        {
            callback(placement);
        }
        Ok(())
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        if self.placement_changed.take().is_some() {
            self.state.placement_callback.borrow_mut().take();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WindowTitleBarHeight {
    #[default]
    Standard,
    Tall,
}

impl Clone for NativeWindow {
    fn clone(&self) -> Self {
        Self {
            state: Rc::clone(&self.state),
            actual_theme_changed: None,
            closed: None,
            published_title: self.published_title,
            published_visuals: self.published_visuals,
            size_changed: None,
            placement_changed: None,
            visuals: self.visuals.clone(),
        }
    }
}

impl NativeWindow {
    pub fn raw_handle(&self) -> Result<*mut core::ffi::c_void, WinUiError> {
        let mut handle = std::ptr::null_mut();
        unsafe {
            self.state
                .window
                .cast::<native::IWindowNative>()?
                .WindowHandle(&mut handle)
                .ok()?;
        }
        Ok(handle)
    }

    pub fn set_title(&self, title: &str) -> Result<(), WinUiError> {
        self.state.window.SetTitle(title).map_err(Into::into)
    }

    pub(crate) fn apply_publication(
        &mut self,
        title: Option<&str>,
        visuals: Option<&WindowVisuals>,
        initial: bool,
    ) -> Result<(), WinUiError> {
        if let Some(title) = title {
            self.set_title(title)?;
            self.published_title = true;
        } else if self.published_title {
            self.set_title("")?;
            self.published_title = false;
        }

        if let Some(visuals) = visuals {
            if initial
                && let Some(position) = visuals
                    .initial_placement
                    .map(|placement| ScreenPoint::new(placement.x, placement.y))
                    .or(visuals.initial_position)
            {
                // Resolve the target DPI before applying DIP constraints and client sizing.
                window_placement::position_hidden(self.raw_handle()?.cast(), position)?;
            }
            self.apply_visuals(visuals, initial)?;
            if initial && let Some(placement) = visuals.initial_placement {
                window_placement::restore_hidden(self.raw_handle()?.cast(), placement)?;
                self.state.maximize_on_first_show.set(placement.maximized);
            }
            self.published_visuals = true;
        } else if self.published_visuals {
            self.apply_visuals(&WindowVisuals::default(), false)?;
            self.published_visuals = false;
        }

        Ok(())
    }

    pub(crate) fn set_size_observer(
        &mut self,
        observer: Option<Rc<dyn Fn(WindowSize)>>,
    ) -> Result<(), WinUiError> {
        self.size_changed = None;
        self.size_changed = observer
            .map(|observer| {
                self.state.root_element.SizeChanged(move |_, args| {
                    let Some(args) = args.as_ref() else {
                        return;
                    };
                    match args.NewSize() {
                        Ok(size) => observer(WindowSize {
                            width: f64::from(size.width),
                            height: f64::from(size.height),
                        }),
                        Err(error) => report_error(error),
                    }
                })
            })
            .transpose()?;
        Ok(())
    }

    pub(crate) fn set_color_scheme_observer(
        &mut self,
        observer: Option<Rc<dyn Fn(ColorScheme)>>,
    ) -> Result<(), WinUiError> {
        self.actual_theme_changed = None;
        self.actual_theme_changed = observer
            .map(|observer| {
                let initial = match self.state.root_element.ActualTheme()? {
                    native::ElementTheme::Dark => ColorScheme::Dark,
                    _ => ColorScheme::Light,
                };
                let last = Cell::new(initial);
                observer(initial);
                self.state
                    .root_element
                    .ActualThemeChanged(move |sender, _| {
                        let Some(sender) = sender.as_ref() else {
                            return;
                        };
                        match sender.ActualTheme() {
                            Ok(theme) => {
                                let scheme = match theme {
                                    native::ElementTheme::Dark => ColorScheme::Dark,
                                    _ => ColorScheme::Light,
                                };
                                if last.replace(scheme) != scheme {
                                    observer(scheme);
                                }
                            }
                            Err(error) => report_error(error),
                        }
                    })
            })
            .transpose()?;

        Ok(())
    }

    fn apply_visuals(&mut self, visuals: &WindowVisuals, initial: bool) -> Result<(), WinUiError> {
        let changes = window_visual_changes(&self.visuals, visuals);
        let window_2 = self.state.window.cast::<native::IWindow2>()?;
        let app_window = window_2.AppWindow()?;
        let mut hwnd = None;
        let mut window_handle = || -> Result<*mut core::ffi::c_void, WinUiError> {
            if let Some(hwnd) = hwnd {
                return Ok(hwnd);
            }
            let value = self.raw_handle()?;
            hwnd = Some(value);
            Ok(value)
        };

        if changes.backdrop {
            match visuals.backdrop {
                WindowBackdrop::None => {
                    window_2.SetSystemBackdrop(None::<&native::SystemBackdrop>)?;
                }
                WindowBackdrop::Mica | WindowBackdrop::MicaAlt => {
                    let mica = native::MicaBackdrop::new()?;
                    mica.SetKind(match visuals.backdrop {
                        WindowBackdrop::Mica => native::MicaKind::Base,
                        WindowBackdrop::MicaAlt => native::MicaKind::BaseAlt,
                        _ => unreachable!(),
                    })?;
                    let backdrop: native::SystemBackdrop = mica.cast()?;
                    window_2.SetSystemBackdrop(&backdrop)?;
                }
                WindowBackdrop::Acrylic => {
                    let backdrop: native::SystemBackdrop =
                        native::DesktopAcrylicBackdrop::new()?.cast()?;
                    window_2.SetSystemBackdrop(&backdrop)?;
                }
            }
            self.state
                .surface
                .cast::<native::FrameworkElement>()?
                .SetStyle(
                    (visuals.backdrop == WindowBackdrop::None)
                        .then_some(&self.state.background_style),
                )?;
        }

        if changes.theme {
            set_title_bar_theme(
                &self.state.window,
                title_bar_theme(visuals.theme, self.state.draws_title_bar.get()),
            )?;
            self.state
                .surface
                .cast::<native::FrameworkElement>()?
                .SetRequestedTheme(match visuals.theme {
                    WindowTheme::System => native::ElementTheme::Default,
                    WindowTheme::Light => native::ElementTheme::Light,
                    WindowTheme::Dark => native::ElementTheme::Dark,
                })?;
        }

        if changes.icon {
            if let Some(path) = &visuals.icon {
                app_window.SetIcon(path)?;
            } else {
                clear_window_icon(window_handle()?);
            }
        }

        if changes.constraints || initial {
            let presenter = app_window
                .Presenter()?
                .cast::<native::IOverlappedPresenter3>()?;
            let (min_width, min_height, max_width, max_height) =
                if let Some(constraints) = visuals.constraints {
                    let dpi = unsafe { native::GetDpiForWindow(window_handle()?.cast()) }.max(96);
                    let pixels = |dips: f64| (dips * f64::from(dpi) / 96.0).round() as i32;
                    let client_window = app_window.cast::<native::IAppWindow2>()?;
                    let outer = app_window.Size()?;
                    let inner = client_window.ClientSize()?;
                    let non_client_width = outer.width.saturating_sub(inner.width);
                    let non_client_height = outer.height.saturating_sub(inner.height);
                    (
                        constraints
                            .min_width
                            .map(|value| pixels(value).saturating_add(non_client_width)),
                        constraints
                            .min_height
                            .map(|value| pixels(value).saturating_add(non_client_height)),
                        constraints
                            .max_width
                            .map(|value| pixels(value).saturating_add(non_client_width)),
                        constraints
                            .max_height
                            .map(|value| pixels(value).saturating_add(non_client_height)),
                    )
                } else {
                    (None, None, None, None)
                };
            presenter.SetPreferredMinimumWidth(min_width)?;
            presenter.SetPreferredMinimumHeight(min_height)?;
            presenter.SetPreferredMaximumWidth(max_width)?;
            presenter.SetPreferredMaximumHeight(max_height)?;
        }

        if (changes.client_size || initial)
            && !(initial && visuals.initial_placement.is_some())
            && let Some((width, height)) = visuals.client_size
        {
            let dpi = unsafe { native::GetDpiForWindow(window_handle()?.cast()) }.max(96);
            let pixels = |dips: f64| (dips * f64::from(dpi) / 96.0).round() as i32;
            app_window
                .cast::<native::IAppWindow2>()?
                .ResizeClient(native::SizeInt32 {
                    width: pixels(width),
                    height: pixels(height),
                })?;
        }

        self.visuals = visuals.clone();
        Ok(())
    }

    pub fn activate(&self) -> Result<(), WinUiError> {
        self.show(true)
    }

    /// Shows the window, activating it when `activate` is set. Without activation the window is
    /// shown through `AppWindow.Show(false)`, so it doesn't take focus, unless its first show is
    /// maximized: maximizing always activates.
    pub(crate) fn show(&self, activate: bool) -> Result<(), WinUiError> {
        let maximize = self.state.maximize_on_first_show.replace(false);
        if maximize {
            window_placement::show_maximized(self.raw_handle()?.cast())?;
        }
        if activate || maximize {
            self.state.window.Activate()?;
        } else {
            self.state
                .window
                .cast::<native::IWindow2>()?
                .AppWindow()?
                .ShowWithActivation(false)?;
        }
        self.state.shown.set(true);
        self.state.observe_placement()?;
        Ok(())
    }

    pub(crate) fn restore_and_activate(&self) -> Result<(), WinUiError> {
        let hwnd = self.raw_handle()?.cast();
        unsafe {
            if native::IsIconic(hwnd).as_bool() {
                _ = native::ShowWindow(hwnd, native::SW_RESTORE);
            }
        }
        self.activate()
    }

    pub(crate) fn set_placement_observer(
        &mut self,
        observer: Option<Rc<dyn Fn(WindowPlacement)>>,
    ) -> Result<(), WinUiError> {
        self.placement_changed = None;
        self.state.last_placement.set(None);
        *self.state.placement_callback.borrow_mut() = observer;
        if self.state.placement_callback.borrow().is_some() {
            let state = Rc::downgrade(&self.state);
            self.placement_changed = Some(
                self.state
                    .window
                    .cast::<native::IWindow2>()?
                    .AppWindow()?
                    .Changed(move |_, _| {
                        if let Some(state) = state.upgrade()
                            && let Err(error) = state.observe_placement()
                        {
                            report_error(error);
                        }
                    })?,
            );
            self.state.observe_placement()?;
        }
        Ok(())
    }

    pub fn close(&self) -> Result<(), WinUiError> {
        self.state.window.Close().map_err(Into::into)
    }

    pub fn set_closed(
        &mut self,
        callback: impl Fn() -> windows_core::Result<()> + 'static,
    ) -> Result<(), WinUiError> {
        let state = Rc::downgrade(&self.state);
        self.closed = Some(self.state.window.Closed(move |_, _| {
            if let Some(state) = state.upgrade() {
                state.closed.set(true);
            }
            if let Err(error) = callback() {
                report_error(error);
            }
        })?);
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct WindowVisualChanges {
    backdrop: bool,
    client_size: bool,
    constraints: bool,
    icon: bool,
    theme: bool,
}

fn window_visual_changes(previous: &WindowVisuals, next: &WindowVisuals) -> WindowVisualChanges {
    WindowVisualChanges {
        backdrop: previous.backdrop != next.backdrop,
        client_size: previous.client_size != next.client_size,
        constraints: previous.constraints != next.constraints,
        icon: previous.icon != next.icon,
        theme: previous.theme != next.theme,
    }
}

/// `TitleBarTheme::Legacy`, which the generated bindings leave out: the title bar keeps the colours
/// it was given, or Windows' defaults for the app mode, and WinAppSDK doesn't redraw it by itself.
const TITLE_BAR_THEME_LEGACY: native::TitleBarTheme = native::TitleBarTheme(0);

/// The `AppWindowTitleBar.PreferredTheme` for a window in `theme`; `draws_title_bar`: WinAppSDK
/// draws the window's title bar itself (content was extended into it).
///
/// Such a window keeps `Legacy`, whatever its theme. With any other value WinAppSDK redraws that
/// title bar on the thread-pool thread that raises `UISettings.ColorValuesChanged`, while the UI
/// thread redraws it for the `WM_SYSCOLORCHANGE` the same switch sends; the two race on one
/// composition surface, and turning high contrast on or off (with the theme change around it)
/// crashed the app in dcomp.dll (`CCompositionSurface::EndDraw`) now and then (Okojo#2649). For the
/// system theme `Legacy` draws the caption buttons as `UseDefaultAppMode` does (both follow the
/// app mode, and high contrast takes the system colours either way). A forced Light or Dark
/// theme's caption buttons follow the app mode too. A window with the system's title bar keeps
/// its theme: there WinAppSDK only sets DWM's dark mode attribute, and draws nothing.
fn title_bar_theme(theme: WindowTheme, draws_title_bar: bool) -> native::TitleBarTheme {
    if draws_title_bar {
        return TITLE_BAR_THEME_LEGACY;
    }
    match theme {
        WindowTheme::System => native::TitleBarTheme::UseDefaultAppMode,
        WindowTheme::Light => native::TitleBarTheme::Light,
        WindowTheme::Dark => native::TitleBarTheme::Dark,
    }
}

fn set_title_bar_theme(
    window: &native::Window,
    value: native::TitleBarTheme,
) -> Result<(), WinUiError> {
    window
        .cast::<native::IWindow2>()?
        .AppWindow()?
        .TitleBar()?
        .cast::<native::IAppWindowTitleBar3>()?
        .SetPreferredTheme(value)?;
    Ok(())
}

fn clear_window_icon(hwnd: *mut core::ffi::c_void) {
    unsafe {
        _ = native::SendMessageW(
            hwnd.cast(),
            native::WM_SETICON as u32,
            native::ICON_BIG as usize,
            0,
        );
        _ = native::SendMessageW(
            hwnd.cast(),
            native::WM_SETICON as u32,
            native::ICON_SMALL as usize,
            0,
        );
    }
}

include!("hosting.rs");

#[cfg(any(test, feature = "test"))]
#[path = "../../test_support/native/winui.rs"]
mod test_support;

include!("objects.rs");
include!("events.rs");
include!("relations.rs");

include!("adapter.rs");

fn relation_contract(
    kind: ObjectType,
    relation: RelationId,
) -> Result<&'static RelationContract, WinUiError> {
    relation_contracts(kind)
        .iter()
        .find(|contract| contract.id == relation)
        .ok_or(WinUiError::MissingContract(kind, relation))
}

fn com_identity(value: &impl Interface) -> Result<usize, WinUiError> {
    Ok(value.cast::<windows_core::IUnknown>()?.as_raw() as usize)
}

/// Reads a `DataItem`'s text from its native property map.
fn data_item_text(item: &IInspectable, key: &HSTRING) -> windows_core::Result<HSTRING> {
    let properties = item.cast::<IMap<HSTRING, IInspectable>>()?;
    if !properties.HasKey(key)? {
        return Ok(HSTRING::new());
    }
    properties
        .Lookup(key)?
        .cast::<windows_reference::IReference<HSTRING>>()?
        .Value()
}

/// Connects a ListView item container's content to its item, or disconnects it. The item
/// template binds its presenter to the item's content element, and XAML keeps a recycled
/// container bound to its last item, so the element stays that container's child. Binding the
/// element in another container then silently fails and that container keeps showing its
/// previous content. Disconnecting the container an item was shown in before (as another is
/// prepared for it, or before the item is removed) releases the element; a prepared container is
/// connected again to its new item. A recycled container is left connected: XAML may give it
/// back to the same item without preparing it again.
fn set_list_container_connected(
    container: &native::DependencyObject,
    connected: bool,
) -> windows_core::Result<()> {
    let Ok(root) = container
        .cast::<native::IContentControl>()?
        .ContentTemplateRoot()
    else {
        return Ok(());
    };
    if connected {
        root.cast::<native::DependencyObject>()?
            .ClearValue(&native::FrameworkElement::DataContextProperty()?)
    } else {
        root.cast::<native::IFrameworkElement>()?
            .SetDataContext(None::<&IInspectable>)
    }
}

/// Disconnects `container`, which an item was last prepared in, when its presenter still shows
/// that item's content element, so that the container now preparing the item can show it.
fn release_list_item_content(
    container: &native::DependencyObject,
    item: &IInspectable,
    content_key: &HSTRING,
) -> windows_core::Result<()> {
    let Ok(root) = container
        .cast::<native::IContentControl>()?
        .ContentTemplateRoot()
    else {
        return Ok(());
    };
    let Ok(shown) = native::VisualTreeHelper::GetChild(&root, 0) else {
        return Ok(());
    };
    let properties = item.cast::<IMap<HSTRING, IInspectable>>()?;
    if !properties.HasKey(content_key)? {
        return Ok(());
    }
    let content = properties.Lookup(content_key)?;
    if shown.cast::<windows_core::IUnknown>()? == content.cast::<windows_core::IUnknown>()? {
        set_list_container_connected(container, false)?;
    }
    Ok(())
}

/// The container each ListView item was last prepared in, keyed by item identity.
struct ListHosts<C> {
    hosts: HashMap<usize, C>,
}

impl<C> Default for ListHosts<C> {
    fn default() -> Self {
        Self {
            hosts: HashMap::new(),
        }
    }
}

impl<C: Clone + PartialEq> ListHosts<C> {
    /// Records that `container` is prepared for `item`, and returns the other container the item
    /// was last prepared in, which may still hold the item's content. A container hosts one item.
    fn prepare(&mut self, item: usize, container: &C) -> Option<C> {
        self.hosts
            .retain(|key, host| *key == item || host != container);
        self.hosts
            .insert(item, container.clone())
            .filter(|previous| previous != container)
    }

    /// Drops what is recorded for `item`, whose identity (an address) another item may reuse once
    /// it is released, and which would otherwise keep its container alive.
    fn forget(&mut self, item: usize) {
        self.hosts.remove(&item);
    }
}

/// A ListView container and the item it was last prepared for.
struct ListRow<C> {
    container: C,
    item: IInspectable,
    /// Its container is in the recycle queue, which keeps its content on purpose.
    recycled: bool,
}

/// The containers a ListView has prepared, by container identity.
struct ListRows<C> {
    rows: HashMap<usize, ListRow<C>>,
}

impl<C> Default for ListRows<C> {
    fn default() -> Self {
        Self {
            rows: HashMap::new(),
        }
    }
}

impl<C: Clone> ListRows<C> {
    fn prepared(&mut self, id: usize, container: &C, item: &IInspectable) {
        self.rows.insert(
            id,
            ListRow {
                container: container.clone(),
                item: item.clone(),
                recycled: false,
            },
        );
    }

    fn recycled(&mut self, id: usize) {
        if let Some(row) = self.rows.get_mut(&id) {
            row.recycled = true;
        }
    }

    /// The containers showing an item, which leaves out those in the recycle queue.
    fn live(&self) -> impl Iterator<Item = &ListRow<C>> {
        self.rows.values().filter(|row| !row.recycled)
    }
}

/// Whether a container shows a content element other than its item's: `shown` and `content` are
/// the identities of the element in its presenter and of the one in the item's map, `None` when
/// there is none (the presenter shows text or has not been laid out yet).
fn shows_other_content(shown: Option<usize>, content: Option<usize>) -> bool {
    matches!((shown, content), (Some(shown), Some(content)) if shown != content)
}

/// The identity of the content element a container's presenter shows.
fn shown_content(container: &native::DependencyObject) -> Option<usize> {
    let root = container
        .cast::<native::IContentControl>()
        .ok()?
        .ContentTemplateRoot()
        .ok()?;
    let shown = native::VisualTreeHelper::GetChild(&root, 0).ok()?;
    com_identity(&shown).ok()
}

/// The identity of the content element in an item's map; `None` while it holds only the text.
fn item_content(item: &IInspectable, key: &HSTRING) -> Option<usize> {
    let properties = item.cast::<IMap<HSTRING, IInspectable>>().ok()?;
    if !properties.HasKey(key).ok()? {
        return None;
    }
    let content = properties.Lookup(key).ok()?;
    content.cast::<native::UIElement>().ok()?;
    com_identity(&content).ok()
}

/// Checks the ListView's containers once layout has applied their bindings, and connects again
/// those that still show another item's content.
///
/// A container is connected to its item by a binding that layout applies later, not as the
/// container is prepared. An item's content element can be in one presenter only. When the
/// element is still in another presenter as the binding is applied, XAML rejects it without a
/// word and does not try again: the container keeps the element of the item it showed before
/// (Okojo#624). By the time layout has finished the other presenter has let go, so connecting
/// the container again binds the element. A timer checks a moment after the last container was
/// prepared, and again after each repair, up to `SETTLE_ATTEMPTS` times.
struct ListSettle {
    timer: native::DispatcherQueueTimer,
    attempts: Rc<Cell<u32>>,
    _tick: windows_core::EventRevoker,
}

const SETTLE_DELAY_MS: u64 = 150;
const SETTLE_ATTEMPTS: u32 = 5;

impl ListSettle {
    fn new(
        rows: Rc<RefCell<ListRows<native::DependencyObject>>>,
        content_key: HSTRING,
    ) -> windows_core::Result<Self> {
        let timer = native::DispatcherQueue::GetForCurrentThread()?.CreateTimer()?;
        timer.SetInterval(TimeSpan::try_from(Duration::from_millis(SETTLE_DELAY_MS)).unwrap())?;
        timer.SetIsRepeating(false)?;
        let attempts = Rc::new(Cell::new(0));
        let tick_attempts = Rc::clone(&attempts);
        let tick = timer.Tick(move |sender, _| {
            let stale: Vec<_> = rows
                .borrow()
                .live()
                .filter(|row| {
                    shows_other_content(
                        shown_content(&row.container),
                        item_content(&row.item, &content_key),
                    )
                })
                .map(|row| row.container.clone())
                .collect();
            for container in &stale {
                let result = set_list_container_connected(container, false)
                    .and_then(|()| set_list_container_connected(container, true));
                if let Err(error) = result {
                    report_error(error);
                }
            }
            if stale.is_empty() || tick_attempts.get() >= SETTLE_ATTEMPTS {
                tick_attempts.set(0);
            } else if let Some(timer) = sender.as_ref() {
                tick_attempts.set(tick_attempts.get() + 1);
                _ = timer.Start();
            }
        })?;
        Ok(Self {
            timer,
            attempts,
            _tick: tick,
        })
    }

    /// A container was prepared: check again once layout has run.
    fn arm(&self) {
        self.attempts.set(0);
        _ = self.timer.Stop();
        _ = self.timer.Start();
    }
}

/// The ListView items whose content waits for a container (`Mutation::DeferContent`).
#[derive(Debug)]
struct WaitingContent<K> {
    items: HashMap<K, bool>,
}

impl<K> Default for WaitingContent<K> {
    fn default() -> Self {
        Self {
            items: HashMap::new(),
        }
    }
}

impl<K: Copy + Eq + std::hash::Hash> WaitingContent<K> {
    /// `item`'s content waits until a container is prepared for it.
    fn defer(&mut self, item: K) {
        self.items.insert(item, false);
    }

    /// `item`'s content is mounted, or it has none or is gone.
    fn end(&mut self, item: K) {
        self.items.remove(&item);
    }

    /// A container is prepared for `item`. `None` when its content does not wait; otherwise
    /// whether to ask for the content now: only the first container prepared asks, and the item
    /// waits until its content is attached.
    fn prepare(&mut self, item: K) -> Option<bool> {
        let requested = self.items.get_mut(&item)?;
        Some(!std::mem::replace(requested, true))
    }
}

/// The `DataItem` property map key holding the item's UI Automation id.
const DATA_AUTOMATION_ID_KEY: &str = "WindowsReactorAutomationId";

/// Names a ListView item container after its `DataItem` and gives it the item's automation id,
/// since the item template's content does not name the container for UI Automation.
fn name_list_container(
    container: &native::DependencyObject,
    item: &IInspectable,
    key: &HSTRING,
) -> windows_core::Result<()> {
    native::AutomationProperties::SetName(
        container,
        &data_item_text(item, key)?.to_string_lossy(),
    )?;
    let id = data_item_text(item, &HSTRING::from(DATA_AUTOMATION_ID_KEY))?;
    native::AutomationProperties::SetAutomationId(container, &id.to_string_lossy())
}

/// The native value of a resource override.
fn resource_value(value: &ResourceValue) -> windows_core::Result<IInspectable> {
    Ok(match value {
        ResourceValue::Color(value) => solid_color_brush(*value)?.into(),
        ResourceValue::Thickness(value) => windows_reference::IReference::from(native::Thickness {
            left: value.left,
            top: value.top,
            right: value.right,
            bottom: value.bottom,
        })
        .into(),
        ResourceValue::CornerRadius(value) => {
            windows_reference::IReference::from(native::CornerRadius {
                top_left: value.top_left,
                top_right: value.top_right,
                bottom_right: value.bottom_right,
                bottom_left: value.bottom_left,
            })
            .into()
        }
        ResourceValue::Double(value) => windows_reference::IReference::from(*value).into(),
    })
}

/// The resource key under which a ListView item container records the overrides it was given.
const CONTAINER_RESOURCES_KEY: &str = "WindowsReactorContainerResources";

/// Applies a `DataItem`'s container resource overrides to the container now showing it, removing
/// any that another item left on a recycled container.
fn set_list_container_resources(
    container: &native::DependencyObject,
    item: &IInspectable,
    data_items: &RefCell<HashMap<usize, ObjectId>>,
    resources: &RefCell<ContainerResources>,
) -> windows_core::Result<()> {
    let resources = resources.borrow();
    let overrides = data_items
        .borrow()
        .get(&com_identity(item)?)
        .and_then(|object| resources.items.get(object))
        .cloned()
        .unwrap_or_default();
    if resources.keys.is_empty() {
        return Ok(());
    }
    let map = container
        .cast::<native::IFrameworkElement>()?
        .Resources()?
        .cast::<IMap<IInspectable, IInspectable>>()?;
    // The container records the overrides it was given, so that a container prepared again for
    // the same overrides (a header row recycled into another header row) is left alone.
    let marker = windows_reference::IReference::from(CONTAINER_RESOURCES_KEY);
    let applied = if map.HasKey(&marker)? {
        map.Lookup(&marker)?
            .cast::<windows_reference::IReference<HSTRING>>()?
            .Value()?
    } else {
        HSTRING::new()
    };
    let desired = if overrides.values().next().is_none() {
        HSTRING::new()
    } else {
        HSTRING::from(format!("{overrides:?}"))
    };
    if applied == desired {
        return Ok(());
    }
    for key in &resources.keys {
        if !overrides.values().any(|(desired, _)| desired == key) {
            let key = windows_reference::IReference::from(key.as_str());
            if map.HasKey(&key)? {
                map.Remove(&key)?;
            }
        }
    }
    for (key, value) in overrides.values() {
        map.Insert(
            &windows_reference::IReference::from(key),
            &resource_value(value)?,
        )?;
    }
    if desired.is_empty() {
        map.Remove(&marker)?;
    } else {
        let value: IInspectable = windows_reference::IReference::from(desired).into();
        map.Insert(&marker, &value)?;
    }
    // The container's template resolved its theme resources when it was applied, so apply the
    // template from its style again to pick up the changed overrides.
    container
        .cast::<native::IControl>()?
        .SetTemplate(None::<&native::ControlTemplate>)?;
    container.ClearValue(&native::Control::TemplateProperty()?)
}

/// Builds the native collection for a list of theme transitions; an empty list gives an empty
/// collection, which turns the transitions off rather than leaving a style's in place.
fn theme_transition_collection(
    transitions: &[ThemeTransition],
) -> windows_core::Result<native::TransitionCollection> {
    let collection = native::TransitionCollection::new()?;
    for transition in transitions {
        let transition = match transition {
            ThemeTransition::Reposition => {
                native::RepositionThemeTransition::new()?.cast::<native::Transition>()?
            }
        };
        collection.Append(&transition)?;
    }
    Ok(collection)
}

/// Applies a ListView's item minimum height to one of its containers; clearing restores the
/// height from the container's style.
fn set_list_container_min_height(
    container: &native::DependencyObject,
    height: Option<f64>,
) -> windows_core::Result<()> {
    match height {
        Some(height) => container
            .cast::<native::IFrameworkElement>()?
            .SetMinHeight(height),
        None => container.ClearValue(&native::FrameworkElement::MinHeightProperty()?),
    }
}

/// The selected items, in selection order and by COM identity, that a ListView items replacement
/// (`replace_items`) keeps and selects again: those not in `removed`.
/// The edits that turn a list's selection, the items with COM identities `selected` in selection
/// order, into `wanted`: the indices to remove, highest first (so each stays valid), and the
/// wanted identities to append, in their order and once each.
fn selection_edits(selected: &[usize], wanted: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let removals = (0..selected.len())
        .rev()
        .filter(|index| !wanted.contains(&selected[*index]))
        .collect();
    let mut appends: Vec<usize> = Vec::new();
    for identity in wanted {
        if !selected.contains(identity) && !appends.contains(identity) {
            appends.push(*identity);
        }
    }
    (removals, appends)
}

/// Where `list`'s item `value` lies against the list's viewport: its realized container's top and
/// bottom, in DIPs from the top of the list's ScrollViewer, and the viewport's height (the
/// ScrollViewer's). `None` when the item has no realized container (it is out of view, or the list
/// isn't laid out) or the list has no ScrollViewer yet.
fn list_item_span(
    list: &native::ListView,
    value: &IInspectable,
) -> Result<Option<ItemSpan>, WinUiError> {
    let container = match list
        .cast::<native::IItemContainerMapping>()?
        .ContainerFromItem(value)
    {
        Ok(container) => container,
        // No realized container (a null result).
        Err(error) if error.code().is_ok() => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let Some(scroller) = find_scroller(&list.cast::<native::DependencyObject>()?) else {
        return Ok(None);
    };
    let scroller = scroller.cast::<native::UIElement>()?;
    let top = container
        .cast::<native::IUIElement>()?
        .TransformToVisual(&scroller)?
        .TransformPoint(native::Point { x: 0.0, y: 0.0 })?
        .y;
    let height = |element: &native::DependencyObject| {
        element.cast::<native::IFrameworkElement>()?.ActualHeight()
    };
    let top = f64::from(top);
    Ok(Some(ItemSpan {
        top,
        bottom: top + height(&container)?,
        viewport: height(&scroller.cast()?)?,
    }))
}

/// A list item's container against its list's viewport (`list_item_span`), in DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ItemSpan {
    /// The container's top and bottom, from the viewport's top.
    top: f64,
    bottom: f64,
    /// The viewport's height.
    viewport: f64,
}

/// Whether a list item must be scrolled to be fully in view: it has no realized container
/// (`None`), or its container reaches above the viewport's top or below its bottom. Half a DIP of
/// slack takes up layout rounding, so an item that fits exactly doesn't scroll.
fn needs_scrolling_into_view(span: Option<ItemSpan>) -> bool {
    const SLACK: f64 = 0.5;
    span.is_none_or(|span| span.top < -SLACK || span.bottom > span.viewport + SLACK)
}

fn kept_selection<T>(selected: Vec<(usize, T)>, removed: &HashSet<usize>) -> Vec<T> {
    selected
        .into_iter()
        .filter(|(identity, _)| !removed.contains(identity))
        .map(|(_, item)| item)
        .collect()
}

fn simulate_active_slot_reorder<T: Clone>(
    current: &mut [(usize, T)],
    active: &HashSet<usize>,
    desired: &[usize],
) -> Option<Vec<(usize, usize, T, T)>> {
    let slots = current
        .iter()
        .enumerate()
        .filter_map(|(index, (identity, _))| active.contains(identity).then_some(index))
        .collect::<Vec<_>>();
    if slots.len() != desired.len() || active.len() != desired.len() {
        return None;
    }
    let mut swaps = Vec::new();
    for (desired_index, left) in slots.iter().copied().enumerate() {
        if current[left].0 == desired[desired_index] {
            continue;
        }
        let right = slots[desired_index + 1..]
            .iter()
            .copied()
            .find(|right| current[*right].0 == desired[desired_index])?;
        let left_value = current[right].1.clone();
        let right_value = current[left].1.clone();
        current.swap(left, right);
        swaps.push((left, right, left_value, right_value));
    }
    current
        .iter()
        .filter_map(|(identity, _)| active.contains(identity).then_some(*identity))
        .eq(desired.iter().copied())
        .then_some(swaps)
}

fn index32(index: usize) -> Result<u32, WinUiError> {
    index
        .try_into()
        .map_err(|_| WinUiError::IndexOverflow(index))
}

fn native_selection_index(value: Option<usize>) -> Result<i32, WinUiError> {
    value
        .map(|value| i32::try_from(value).map_err(|_| WinUiError::IndexOverflow(value)))
        .transpose()
        .map(|value| value.unwrap_or(-1))
}

fn selection_index(value: i32) -> Result<Option<usize>, windows_core::Error> {
    match value {
        -1 => Ok(None),
        0.. => Ok(Some(value as usize)),
        _ => Err(windows_core::Error::new(
            HRESULT(0x80070057_u32 as i32),
            "invalid negative selection index",
        )),
    }
}

fn native_number_box_value(value: Option<f64>) -> f64 {
    value.unwrap_or(f64::NAN)
}

fn number_box_value(value: f64) -> Option<f64> {
    (!value.is_nan()).then_some(value)
}

fn native_rating_value(value: Option<f64>) -> f64 {
    value.unwrap_or(-1.0)
}

fn rating_value(value: f64) -> Option<f64> {
    (value != -1.0).then_some(value)
}

fn read_rich_edit_text(value: &native::RichEditBox) -> windows_core::Result<Rc<str>> {
    let document = value.Document()?;
    let mut text = HSTRING::new();
    document.GetText(native::TextGetOptions::UseLf, &mut text)?;
    Ok(Rc::from(text.to_string_lossy()))
}

fn set_rich_edit_text(value: &native::RichEditBox, text: &str) -> Result<(), WinUiError> {
    if read_rich_edit_text(value)
        .map_err(WinUiError::from)?
        .as_ref()
        == text
    {
        return Ok(());
    }
    let document = value.Document()?;
    let read_only = value.IsReadOnly()?;
    if read_only {
        value.SetIsReadOnly(false)?;
    }
    let write = document
        .SetText(native::TextSetOptions::None, text)
        .map_err(WinUiError::from);
    let restore = if read_only {
        value.SetIsReadOnly(true).map_err(WinUiError::from)
    } else {
        Ok(())
    };
    write.and(restore)
}

fn native_grid_length(length: GridLength) -> native::GridLength {
    let (value, grid_unit_type) = match length.size {
        GridLengthSize::Auto => (0.0, native::GridUnitType::Auto),
        GridLengthSize::Pixel(value) => (value, native::GridUnitType::Pixel),
        GridLengthSize::Star(value) => (value, native::GridUnitType::Star),
    };
    native::GridLength {
        value,
        grid_unit_type,
    }
}

fn set_grid_definitions(
    grid: &native::Grid,
    values: &[GridLength],
    rows: bool,
) -> Result<(), WinUiError> {
    if rows {
        let definitions = grid.RowDefinitions()?;
        definitions.Clear()?;
        for length in values {
            let definition = native::RowDefinition::new()?;
            definition.SetHeight(native_grid_length(*length))?;
            if let Some(value) = length.min {
                definition.SetMinHeight(value)?;
            }
            if let Some(value) = length.max {
                definition.SetMaxHeight(value)?;
            }
            definitions.Append(&definition)?;
        }
    } else {
        let definitions = grid.ColumnDefinitions()?;
        definitions.Clear()?;
        for length in values {
            let definition = native::ColumnDefinition::new()?;
            definition.SetWidth(native_grid_length(*length))?;
            if let Some(value) = length.min {
                definition.SetMinWidth(value)?;
            }
            if let Some(value) = length.max {
                definition.SetMaxWidth(value)?;
            }
            definitions.Append(&definition)?;
        }
    }
    Ok(())
}

/// Replaces `text`'s `TextHighlighters` with `values` (none clears them). Each highlighter is
/// filled before it is added: WinUI draws a highlighter's ranges as they are when it joins the
/// collection.
fn set_text_highlighters(
    text: &native::TextBlock,
    values: &[TextHighlighter],
) -> Result<(), WinUiError> {
    let highlighters = text.TextHighlighters()?;
    highlighters.Clear()?;
    for value in values {
        let highlighter = native::TextHighlighter::new()?;
        let ranges = highlighter.Ranges()?;
        for range in value.ranges.iter() {
            ranges.Append(native::TextRange {
                start_index: i32::try_from(range.start).unwrap_or(i32::MAX),
                length: i32::try_from(range.length).unwrap_or(i32::MAX),
            })?;
        }
        if let Some(color) = value.background {
            highlighter.SetBackground(&solid_color_brush(color)?)?;
        }
        if let Some(color) = value.foreground {
            highlighter.SetForeground(&solid_color_brush(color)?)?;
        }
        highlighters.Append(&highlighter)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/native/winui.rs"]
mod tests;

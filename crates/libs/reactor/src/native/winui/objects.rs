fn is_implicit_transition(id: PropertyId) -> bool {
    matches!(
        id,
        PropertyId::OpacityTransition
            | PropertyId::ScaleTransition
            | PropertyId::TranslationTransition
    )
}

impl WinUiAdapter {
    fn create(&mut self, object: ObjectId, kind: ObjectType) -> Result<(), WinUiError> {
        if self.handles.contains_key(&object) {
            return Err(WinUiError::DuplicateObject(object));
        }
        let handle = if let Some(handle) =
            GeneratedHandle::create(kind, object, &self.event_queue)?
        {
            Handle::Generated(handle)
        } else {
            match kind {
                ObjectType::TextBox => {
                    let value = native::TextBox::new()?;
                    let event = Rc::new(RefCell::new(NativeTextEvent::default()));
                    let event_for_callback = Rc::clone(&event);
                    let observed_text = Rc::new(RefCell::new(Rc::<str>::from("")));
                    let observed_text_for_event = Rc::clone(&observed_text);
                    let event_queue = Rc::clone(&self.event_queue);
                    let source = value.clone();
                    let text_changed = value.TextChanged(move |_, _| {
                        let text = match source.Text() {
                            Ok(text) => text,
                            Err(error) => {
                                report_error(error);
                                return;
                            }
                        };
                        Self::dispatch_text_changed(
                            &event_for_callback,
                            &observed_text_for_event,
                            &event_queue,
                            object,
                            Rc::from(text),
                        );
                    })?;
                    Handle::TextBox(NativeTextBox {
                        value,
                        event,
                        observed_text,
                        set_count: Cell::new(0),
                        _text_changed: text_changed,
                    })
                }
                ObjectType::TreeView => {
                    let value = native::TreeView::new()?;
                    let template = self.tree_template()?;
                    value
                        .cast::<native::ITreeView2>()?
                        .SetItemTemplate(&template)?;
                    let item_invoked = Rc::new(RefCell::new(NativeStringEvent::default()));
                    let item_event = Rc::clone(&item_invoked);
                    let item_queue = Rc::clone(&self.event_queue);
                    let item_texts = Rc::clone(&self.tree_node_texts);
                    let _item_invoked = value.ItemInvoked(move |_, args| {
                        let args = args.unwrap();
                        let value = args
                            .InvokedItem()
                            .map_err(Into::into)
                            .and_then(|value| {
                                value.cast::<native::ITreeViewNode>().map_err(Into::into)
                            })
                            .and_then(|value| com_identity(&value))
                            .and_then(|identity| {
                                item_texts
                                    .borrow()
                                    .get(&identity)
                                    .cloned()
                                    .ok_or(WinUiError::UnknownTreeNode(identity))
                            });
                        match value {
                            Ok(value) => Self::dispatch(
                                &item_event,
                                &item_queue,
                                object,
                                EventId::ItemInvoked,
                                None,
                                value,
                            ),
                            Err(error) => report_error(error.into()),
                        }
                    })?;
                    Handle::TreeView(NativeTreeView {
                        value,
                        item_invoked,
                        _item_invoked,
                    })
                }
                ObjectType::TreeNode => {
                    let value = native::TreeViewNode::new()?;
                    self.tree_node_texts
                        .borrow_mut()
                        .insert(com_identity(&value)?, Rc::from(""));
                    Handle::TreeNode(NativeTreeNode {
                        value,
                        text: HSTRING::new(),
                        content: None,
                    })
                }
                ObjectType::ListView => {
                    let value = native::ListView::new()?;
                    value
                        .cast::<native::IItemsControl>()?
                        .SetItemTemplate(&self.list_template()?)?;
                    let selection_changed =
                        Rc::new(RefCell::new(NativeSelectionIndexEvent::default()));
                    let selection_event = Rc::clone(&selection_changed);
                    let selection_queue = Rc::clone(&self.event_queue);
                    let selection_source = value.cast::<native::ISelector>()?;
                    let selection_source_for_callback = selection_source.clone();
                    let selected_keys_changed = Rc::new(RefCell::new(NativeKeysEvent::default()));
                    let selected_keys_event = Rc::clone(&selected_keys_changed);
                    let selected_items_source = value.cast::<native::IListViewBase>()?;
                    let data_items = Rc::clone(&self.data_items);
                    let selection_held = Rc::new(Cell::new(false));
                    let selection_changed_held = Rc::clone(&selection_held);
                    let _selection_changed = selection_source.SelectionChanged(move |_, _| {
                        if selection_changed_held.get() {
                            return;
                        }
                        let value = match selection_source_for_callback
                            .SelectedIndex()
                            .and_then(selection_index)
                        {
                            Ok(value) => value,
                            Err(error) => {
                                report_error(error);
                                return;
                            }
                        };
                        let observation = Observation::SetProperty {
                            object,
                            property: Property {
                                id: PropertyId::SelectedIndex,
                                value: PropertyValue::SelectionIndex(value),
                            },
                        };
                        let dispatch = selection_queue.observe(
                            object,
                            EventId::SelectionChanged,
                            observation.clone(),
                        );
                        if dispatch {
                            Self::dispatch(
                                &selection_event,
                                &selection_queue,
                                object,
                                EventId::SelectionChanged,
                                Some(observation),
                                value,
                            );
                        }
                        if let Err(error) = Self::dispatch_selected_items(
                            &selected_keys_event,
                            &selection_queue,
                            object,
                            &selected_items_source,
                            &data_items,
                        ) {
                            report_error(error.into());
                        }
                    })?;
                    let drag_items_completed =
                        Rc::new(RefCell::new(NativeStringListEvent::default()));
                    let drag_event = Rc::clone(&drag_items_completed);
                    let drag_queue = Rc::clone(&self.event_queue);
                    let drag_source = value.cast::<native::IItemsControl>()?;
                    let _drag_items_completed = value
                        .cast::<native::IListViewBase>()?
                        .DragItemsCompleted(move |_, _| match Self::item_tags(&drag_source) {
                            Ok(value) => Self::dispatch(
                                &drag_event,
                                &drag_queue,
                                object,
                                EventId::DragItemsCompleted,
                                None,
                                value,
                            ),
                            Err(error) => report_error(error.into()),
                        })?;
                    let item_click = Rc::new(RefCell::new(NativeKeysEvent::default()));
                    let item_click_event = Rc::clone(&item_click);
                    let item_click_queue = Rc::clone(&self.event_queue);
                    let click_data_items = Rc::clone(&self.data_items);
                    let _item_click = value.cast::<native::IListViewBase>()?.ItemClick(
                        move |_, args| {
                            let result = args
                                .unwrap()
                                .ClickedItem()
                                .map_err(WinUiError::from)
                                .and_then(|item| {
                                    Self::dispatch_clicked_item(
                                        &item_click_event,
                                        &item_click_queue,
                                        object,
                                        &item,
                                        &click_data_items,
                                    )
                                });
                            if let Err(error) = result {
                                report_error(error.into());
                            }
                        },
                    )?;
                    let text_key = self.data_text_key.clone();
                    let content_key = self.data_content_key.clone();
                    let item_min_height = Rc::new(Cell::new(None));
                    let container_min_height = Rc::clone(&item_min_height);
                    let data_items = Rc::clone(&self.data_items);
                    let container_resources = Rc::clone(&self.container_resources);
                    let deferred_content = Rc::clone(&self.deferred_content);
                    let content_queue = Rc::clone(&self.event_queue);
                    let hosts = Rc::clone(&self.list_hosts);
                    // The rows' bindings are applied by the next layout pass: see `ListSettle`.
                    let rows = Rc::new(RefCell::new(
                        ListRows::<native::DependencyObject>::default(),
                    ));
                    let settle = Rc::new(ListSettle::new(
                        Rc::clone(&rows),
                        self.data_content_key.clone(),
                    )?);
                    let container_settle = Rc::clone(&settle);
                    let _container_content_changing = value
                        .cast::<native::IListViewBase>()?
                        .ContainerContentChanging(move |_, args| {
                            let args = args.unwrap();
                            let result = args.InRecycleQueue().and_then(|recycled| {
                                // A recycled container keeps its content: XAML can hand it back
                                // to the same item without preparing it again, and a container
                                // disconnected here would then show nothing (#433). The
                                // container that shows the item next takes the content below.
                                let container: native::DependencyObject =
                                    args.ItemContainer()?.cast()?;
                                let item = args.Item()?;
                                if recycled {
                                    rows.borrow_mut().recycled(com_identity(&container)?);
                                    return Ok(());
                                }
                                rows.borrow_mut()
                                    .prepared(com_identity(&container)?, &container, &item);
                                let id = item.cast::<windows_core::IUnknown>()?.as_raw() as usize;
                                // Whether the item's content waits for a container, and whether
                                // this one asks for it.
                                let object = data_items.borrow().get(&id).copied();
                                let waiting = object
                                    .and_then(|object| deferred_content.borrow_mut().prepare(object));
                                let previous = hosts.borrow_mut().prepare(id, &container);
                                if let Some(previous) = previous {
                                    if waiting.is_some() {
                                        // The previous container shows the item's text, and would
                                        // take the content as well when it arrives: release it.
                                        set_list_container_connected(&previous, false)?;
                                    } else {
                                        release_list_item_content(&previous, &item, &content_key)?;
                                    }
                                }
                                // Connect next: applying resource overrides below may apply the
                                // template again, and the new template root must bind to the item
                                // this container now shows.
                                set_list_container_connected(&container, false)?;
                                set_list_container_connected(&container, true)?;
                                name_list_container(&container, &item, &text_key)?;
                                set_list_container_resources(
                                    &container,
                                    &item,
                                    &data_items,
                                    &container_resources,
                                )?;
                                set_list_container_min_height(
                                    &container,
                                    container_min_height.get(),
                                )?;
                                // The item's content waits for a container: ask for it now.
                                // Until it is mounted the container shows the item's text, and
                                // the binding hands it the content once the item's map holds it.
                                if waiting == Some(true)
                                    && let Some(item) = object
                                {
                                    content_queue
                                        .queue_realization(RealizationRequest::Content { item });
                                }
                                container_settle.arm();
                                Ok(())
                            });
                            if let Err(error) = result {
                                report_error(error);
                            }
                        })?;
                    Handle::ListView(NativeListView {
                        value,
                        selection_changed,
                        drag_items_completed,
                        selected_keys_changed,
                        item_click,
                        _selection_changed,
                        _item_click,
                        _drag_items_completed,
                        _container_content_changing,
                        _settle: settle,
                        item_min_height,
                        selection_held,
                    })
                }
                ObjectType::DataItem => {
                    let values: IObservableMap<HSTRING, IInspectable> =
                        BTreeMap::<HSTRING, Option<IInspectable>>::new().into();
                    self.data_items
                        .borrow_mut()
                        .insert(com_identity(&values)?, object);
                    Handle::Data(values)
                }
                _ => unreachable!("generated object was not created"),
            }
        };
        self.handles.insert(object, handle);
        if kind == ObjectType::ComboBox {
            self.keep_drop_down_in_window(object)?;
        }
        if kind == ObjectType::AutoSuggestBox {
            self.keep_closed_suggestions_out_of_bounds(object)?;
            self.keep_clear_button_shown(object)?;
        }
        if kind == ObjectType::ContentDialog {
            let Some(Handle::Generated(GeneratedHandle::ContentDialog(value))) =
                self.handles.get(&object)
            else {
                unreachable!()
            };
            self.event_queue
                .content_dialogs
                .borrow_mut()
                .create(object, value.value.clone());
        }
        Ok(())
    }

    fn set_transition_properties(
        &self,
        object: ObjectId,
        set: &[Property],
        clear: &[PropertyId],
    ) -> Result<(), WinUiError> {
        for (id, value) in clear
            .iter()
            .map(|id| (*id, None))
            .chain(set.iter().map(|property| (property.id, Some(&property.value))))
            .filter(|(id, _)| is_implicit_transition(*id))
        {
            let Some(Handle::Generated(handle)) = self.handles.get(&object) else {
                return Err(WinUiError::InvalidObject(object));
            };
            handle
                .set_property(id, value, None)
                .ok_or(WinUiError::InvalidObject(object))??;
        }
        Ok(())
    }

    fn set_properties(
        &mut self,
        object: ObjectId,
        set: &[Property],
        clear: &[PropertyId],
        initializing: bool,
    ) -> Result<(), WinUiError> {
        let kind = self.kind(object)?;
        let sorted_clear = (kind == ObjectType::ListView).then(|| {
            let mut clear = clear.to_vec();
            clear.sort_by_key(|property| *property == PropertyId::SelectedIndex);
            clear
        });
        let sorted_set = (kind == ObjectType::ListView).then(|| {
            let mut set = set.to_vec();
            set.sort_by_key(|property| property.id == PropertyId::SelectedIndex);
            set
        });
        let clear = sorted_clear.as_deref().unwrap_or(clear);
        let set = sorted_set.as_deref().unwrap_or(set);
        if matches!(kind, ObjectType::ListView | ObjectType::GridView) {
            if set
                .iter()
                .any(|property| property.id == PropertyId::SelectedIndex)
            {
                self.controlled_index_selectors.insert(object);
            } else if clear.contains(&PropertyId::SelectedIndex) {
                self.controlled_index_selectors.remove(&object);
            }
        }
        if let Some(Handle::Generated(handle)) = self.handles.get_mut(&object) {
            let context = EventContext {
                event_queue: &self.event_queue,
                pending_focus_states: &self.pending_focus_states,
            };
            for property in set {
                handle.subscribe_property_events(object, property.id, context)?;
            }
        }
        // Native setters choose their animation immediately. Apply the new transition policy
        // before target changes, but establish initial values before installing transitions.
        if !initializing {
            self.set_transition_properties(object, set, clear)?;
        }
        if !clear.is_empty()
            && let Some(subscription) = self.image_subscriptions.get(&object)
            && clear.contains(&subscription.property)
        {
            self.release_image(object);
        }
        for property in clear.iter().copied().filter(|id| !is_implicit_transition(*id)) {
            if property == PropertyId::Source
                && let Some(Handle::Generated(GeneratedHandle::Image(control))) =
                    self.handles.get(&object)
            {
                control.invalidate_source_events();
                control.source.set(false);
            }
            let feedback = GeneratedHandle::feedback_expectation(kind, property, None);
            if let Some((event, expectation)) = feedback.clone() {
                self.event_queue
                    .feedback
                    .borrow_mut()
                    .begin(object, event, expectation);
            }
            let selection_feedback = self
                .selection_feedback(object, property)?
                .map(|(owner, event)| (owner, self.begin_selector_write(owner, event)));
            let result = 'apply: {
                match property {
                    PropertyId::Resources => {
                        break 'apply self
                            .set_resource_overrides(object, &ResourceOverrides::default());
                    }
                    PropertyId::KeyboardAccelerators => {
                        break 'apply self
                            .set_key_accelerators(object, &KeyAccelerators::default());
                    }
                    PropertyId::Style if kind == ObjectType::Button => {
                        break 'apply self.set_button_style(object, None);
                    }
                    PropertyId::ActionButtonStyle if kind == ObjectType::TeachingTip => {
                        break 'apply self.set_teaching_tip_action_button_style(object, None);
                    }
                    _ => {}
                }
                if theme_style_info(kind).is_some_and(|(_, properties)| {
                    properties
                        .iter()
                        .any(|(candidate, _)| *candidate == property)
                }) {
                    self.set_theme_brush(object, property, None)?;
                }
                if let Ok(element) = self.ui_element(object)
                    && let Some(result) =
                        GeneratedHandle::set_attached_property(&element, property, None)
                {
                    break 'apply result;
                }
                if let Ok(element) = self.ui_element(object)
                    && let Some(result) =
                        GeneratedHandle::set_visual_property(&element, property, None)
                {
                    break 'apply result;
                }
                if let Ok(element) = self.ui_element(object)
                    && let Some(result) =
                        GeneratedHandle::set_handwritten_property(kind, &element, property, None)
                {
                    break 'apply result;
                }
                if property == PropertyId::Blocks && kind == ObjectType::RichTextBlock {
                    break 'apply self.set_rich_text(object, None);
                }
                if let Some(Handle::Generated(handle)) = self.handles.get(&object)
                    && let Some(result) = handle.set_property(property, None, None)
                {
                    break 'apply result;
                }
                if property == PropertyId::Text
                    && matches!(self.handles.get(&object), Some(Handle::Data(_)))
                {
                    break 'apply self.set_data_text(object, "");
                }
                if property == PropertyId::ContainerResources {
                    break 'apply self.set_container_resources(object, None);
                }
                if property == PropertyId::AutomationId
                    && matches!(self.handles.get(&object), Some(Handle::Data(_)))
                {
                    break 'apply self.set_data_automation_id(object, "");
                }
                break 'apply match (self.handle(object)?, property) {
                    (Handle::TextBox(value), PropertyId::Text) => {
                        Self::set_text_box_text(value, "")
                    }
                    (Handle::TreeNode(value), PropertyId::Text) => {
                        value.text = HSTRING::new();
                        if value.content.is_none() {
                            let content: IInspectable =
                                windows_reference::IReference::from(value.text.clone()).into();
                            value.value.SetContent(&content)?;
                        }
                        Ok(())
                    }
                    (Handle::TreeNode(value), PropertyId::Expanded) => {
                        value.value.SetIsExpanded(false).map_err(Into::into)
                    }
                    (Handle::ListView(value), PropertyId::SelectedIndex) => value
                        .value
                        .cast::<native::ISelector>()?
                        .SetSelectedIndex(-1)
                        .map_err(Into::into),
                    (Handle::ListView(value), PropertyId::ItemMinHeight) => {
                        value.set_item_min_height(None)
                    }
                    (Handle::ListView(value), PropertyId::ItemContainerTransitions) => value
                        .value
                        .cast::<native::IDependencyObject>()
                        .and_then(|list| {
                            native::ItemsControl::ItemContainerTransitionsProperty()
                                .and_then(|property| list.ClearValue(&property))
                        })
                        .map_err(Into::into),
                    _ => Err(WinUiError::InvalidObject(object)),
                };
            };
            let observation = feedback.and_then(|(event, _)| {
                self.event_queue.feedback.borrow_mut().finish(object, event)
            });
            if let Some((owner, feedback)) = selection_feedback {
                self.finish_selector_write(owner, feedback);
            }
            result?;
            if let Some(observation) = observation {
                self.event_queue.queue(Some(observation), None);
                Self::schedule_event_wake(&self.event_queue);
            }
        }
        for property in set.iter().filter(|property| !is_implicit_transition(property.id)) {
            let feedback =
                GeneratedHandle::feedback_expectation(kind, property.id, Some(&property.value));
            if let Some((event, expectation)) = feedback.clone() {
                self.event_queue
                    .feedback
                    .borrow_mut()
                    .begin(object, event, expectation);
            }
            let selection_feedback = self
                .selection_feedback(object, property.id)?
                .map(|(owner, event)| (owner, self.begin_selector_write(owner, event)));
            let result = 'apply: {
                match (property.id, &property.value) {
                    (PropertyId::Resources, PropertyValue::ResourceOverrides(value)) => {
                        break 'apply self.set_resource_overrides(object, value);
                    }
                    (PropertyId::KeyboardAccelerators, PropertyValue::KeyAccelerators(value)) => {
                        break 'apply self.set_key_accelerators(object, value);
                    }
                    (PropertyId::Style, PropertyValue::ButtonStyle(value))
                        if kind == ObjectType::Button =>
                    {
                        break 'apply self.set_button_style(object, Some(*value));
                    }
                    (PropertyId::ActionButtonStyle, PropertyValue::ButtonStyle(value))
                        if kind == ObjectType::TeachingTip =>
                    {
                        break 'apply self
                            .set_teaching_tip_action_button_style(object, Some(*value));
                    }
                    (id, PropertyValue::Brush(Brush::Theme(value)))
                        if theme_style_info(kind).is_some_and(|(_, properties)| {
                            properties.iter().any(|(candidate, _)| *candidate == id)
                        }) =>
                    {
                        if let Ok(element) = self.ui_element(object)
                            && let Some(result) =
                                GeneratedHandle::set_handwritten_property(kind, &element, id, None)
                        {
                            result?;
                        } else if let Some(Handle::Generated(handle)) = self.handles.get(&object)
                            && let Some(result) = handle.set_property(id, None, None)
                        {
                            result?;
                        } else {
                            break 'apply Err(WinUiError::InvalidObject(object));
                        }
                        break 'apply self.set_theme_brush(object, id, Some(*value));
                    }
                    (id, PropertyValue::Brush(Brush::Solid(_)))
                        if theme_style_info(kind).is_some_and(|(_, properties)| {
                            properties.iter().any(|(candidate, _)| *candidate == id)
                        }) =>
                    {
                        self.set_theme_brush(object, id, None)?;
                    }
                    _ => {}
                }
                if let Ok(element) = self.ui_element(object)
                    && let Some(result) = GeneratedHandle::set_attached_property(
                        &element,
                        property.id,
                        Some(&property.value),
                    )
                {
                    break 'apply result;
                }
                if let Ok(element) = self.ui_element(object)
                    && let Some(result) = GeneratedHandle::set_visual_property(
                        &element,
                        property.id,
                        Some(&property.value),
                    )
                {
                    break 'apply result;
                }
                if let Ok(element) = self.ui_element(object)
                    && let Some(result) = GeneratedHandle::set_handwritten_property(
                        kind,
                        &element,
                        property.id,
                        Some(&property.value),
                    )
                {
                    break 'apply result;
                }
                if property.id == PropertyId::Source
                    && let PropertyValue::ImageSource(source) = &property.value
                {
                    break 'apply self.set_image_source(object, source);
                }
                if property.id == PropertyId::Blocks
                    && let PropertyValue::RichText(text) = &property.value
                {
                    break 'apply self.set_rich_text(object, Some(text));
                }
                let image = if let PropertyValue::Icon(icon) = &property.value {
                    self.shared_icon_image(icon)?
                } else {
                    None
                };
                if let Some(Handle::Generated(handle)) = self.handles.get(&object)
                    && let Some(result) = handle.set_property(
                        property.id,
                        Some(&property.value),
                        image.as_ref().map(|image| &image.value),
                    )
                {
                    result?;
                    if matches!(&property.value, PropertyValue::Icon(_)) {
                        self.release_image(object);
                        if let Some(image) = image {
                            self.image_subscriptions.insert(
                                object,
                                ImageSubscription {
                                    property: property.id,
                                    image,
                                    _callback: None,
                                },
                            );
                        }
                    }
                    break 'apply Ok(());
                }
                if property.id == PropertyId::Text
                    && matches!(self.handles.get(&object), Some(Handle::Data(_)))
                    && let PropertyValue::String(text) = &property.value
                {
                    break 'apply self.set_data_text(object, text);
                }
                if let (PropertyId::ContainerResources, PropertyValue::ResourceOverrides(value)) =
                    (property.id, &property.value)
                {
                    break 'apply self.set_container_resources(object, Some(value));
                }
                if property.id == PropertyId::AutomationId
                    && matches!(self.handles.get(&object), Some(Handle::Data(_)))
                    && let PropertyValue::String(id) = &property.value
                {
                    break 'apply self.set_data_automation_id(object, id);
                }
                let tree_node_texts = Rc::clone(&self.tree_node_texts);
                break 'apply match (self.handle(object)?, property.id, &property.value) {
                    (Handle::TextBox(value), PropertyId::Text, PropertyValue::String(text)) => {
                        Self::set_text_box_text(value, text)
                    }
                    (Handle::TreeNode(value), PropertyId::Text, PropertyValue::String(text)) => {
                        value.text = HSTRING::from(text.as_ref());
                        tree_node_texts
                            .borrow_mut()
                            .insert(com_identity(&value.value)?, Rc::clone(text));
                        if value.content.is_none() {
                            let content: IInspectable =
                                windows_reference::IReference::from(value.text.clone()).into();
                            value.value.SetContent(&content)?;
                        }
                        Ok(())
                    }
                    (
                        Handle::TreeNode(value),
                        PropertyId::Expanded,
                        PropertyValue::Bool(expanded),
                    ) => value.value.SetIsExpanded(*expanded).map_err(Into::into),
                    (
                        Handle::ListView(value),
                        PropertyId::SelectedIndex,
                        PropertyValue::SelectionIndex(selected),
                    ) => value
                        .value
                        .cast::<native::ISelector>()?
                        .SetSelectedIndex(native_selection_index(*selected)?)
                        .map_err(Into::into),
                    (
                        Handle::ListView(value),
                        PropertyId::ItemMinHeight,
                        PropertyValue::F64(height),
                    ) => value.set_item_min_height(Some(*height)),
                    (
                        Handle::ListView(value),
                        PropertyId::ItemContainerTransitions,
                        PropertyValue::ThemeTransitions(transitions),
                    ) => theme_transition_collection(transitions)
                        .and_then(|collection| {
                            value
                                .value
                                .cast::<native::IItemsControl>()?
                                .SetItemContainerTransitions(&collection)
                        })
                        .map_err(Into::into),
                    _ => Err(WinUiError::InvalidObject(object)),
                };
            };
            let observation = feedback.and_then(|(event, _)| {
                self.event_queue.feedback.borrow_mut().finish(object, event)
            });
            if let Some((owner, feedback)) = selection_feedback {
                self.finish_selector_write(owner, feedback);
            }
            result?;
            if let Some(observation) = observation {
                self.event_queue.queue(Some(observation), None);
                Self::schedule_event_wake(&self.event_queue);
            }
        }
        if initializing {
            self.set_transition_properties(object, set, clear)?;
        }
        Ok(())
    }

    fn shared_image(
        &mut self,
        source: &ImageSource,
    ) -> Result<Rc<NativeImageSource>, WinUiError> {
        let key = ImageKey(source.value().clone());
        if let Some(image) = self.images.get(&key).and_then(Weak::upgrade) {
            return Ok(image);
        }
        let image = Rc::new(NativeImageSource::new(source.value())?);
        self.images.insert(key, Rc::downgrade(&image));
        Ok(image)
    }

    fn shared_icon_image(
        &mut self,
        icon: &Icon,
    ) -> Result<Option<Rc<NativeImageSource>>, WinUiError> {
        match icon.value() {
            IconValue::Image(source) => self.shared_image(source).map(Some),
            _ => Ok(None),
        }
    }

    fn release_image(&mut self, object: ObjectId) {
        // Keep released images until the batch completes so replacement controls can share them.
        if let Some(subscription) = self.image_subscriptions.remove(&object) {
            self.released_images.push(subscription.image);
        }
    }

    /// Keeps ComboBox `object`'s drop-down inside the window: the `Popup` in its template is
    /// constrained to the root's bounds. WinUI otherwise opens the drop-down as a window of its
    /// own (`PopupWindowSiteBridge`), and once a UI Automation client has read it there, the
    /// ComboBox leaving the tree leaves a dead element in the window's automation tree that
    /// hides every element after it (Okojo#2474).
    ///
    /// The template may come after `Loaded` (a ComboBox under a collapsed ancestor is loaded but
    /// not measured, and so not templated), so `SizeChanged` tries again, as
    /// `ObserveVisibleRange` does, until the Popup is found; then both do nothing. The handlers
    /// hold the ComboBox weakly, and their revokers go with the object (`release_object`).
    fn keep_drop_down_in_window(&mut self, object: ObjectId) -> Result<(), WinUiError> {
        let element = self.ui_element(object)?;
        let weak = element.cast::<native::DependencyObject>()?.downgrade()?;
        let done = Rc::new(Cell::new(false));
        let constrain = Rc::new(move || {
            if !done.get()
                && let Some(combo_box) = weak.upgrade()
            {
                done.set(constrain_popup_to_root_bounds(&combo_box));
            }
        });
        let framework = element.cast::<native::IFrameworkElement>()?;
        let on_loaded = Rc::clone(&constrain);
        let loaded = framework.Loaded(move |_, _| on_loaded())?;
        let size = framework.SizeChanged(move |_, _| constrain())?;
        self.combo_box_drop_downs.insert(object, (loaded, size));
        Ok(())
    }

    /// Keeps AutoSuggestBox `object`'s UI Automation bounds to its text field while its suggestion
    /// list is closed. WinUI takes the box's bounds from its whole template, the suggestion popup's
    /// content included, and that content keeps its last size after the popup closes: once the list
    /// had shown, the box's bounds took in the list's area for good (Okojo#2851: 460x117, then
    /// 461x86, around a 460x32 text field), so voice control and UI Automation clicks aimed at the
    /// box landed below it. The popup's content is collapsed while the popup is closed, and shown
    /// while it is open.
    ///
    /// Hooked once the template has applied, on `Loaded` or the next `SizeChanged`
    /// (`keep_drop_down_in_window`'s reason); then both do nothing. Once hooked it never re-hooks:
    /// the reactor sets no Template on an AutoSuggestBox, so the template's Popup doesn't change.
    /// The handlers hold the box weakly, and their revokers go with the object (`release_object`).
    fn keep_closed_suggestions_out_of_bounds(&mut self, object: ObjectId) -> Result<(), WinUiError> {
        let element = self.ui_element(object)?;
        let weak = element.cast::<native::DependencyObject>()?.downgrade()?;
        let popup = Rc::new(RefCell::new(None));
        let hook = Rc::new(move || {
            // Read and released before hooking: showing or collapsing the popup's content may
            // raise this again.
            let hooked = popup.borrow().is_some();
            if !hooked
                && let Some(root) = weak.upgrade()
                && let Some(handlers) = hook_suggestion_popup(&root)
            {
                popup.replace(Some(handlers));
            }
        });
        let framework = element.cast::<native::IFrameworkElement>()?;
        let on_loaded = Rc::clone(&hook);
        let loaded = framework.Loaded(move |_, _| on_loaded())?;
        let size = framework.SizeChanged(move |_, _| hook())?;
        self.suggestion_popups.insert(object, (loaded, size));
        Ok(())
    }

    /// Keeps the clear button (the X) of AutoSuggestBox `object` shown while the box has a query
    /// icon and holds text. WinUI shows it only while the text field has the focus, so a search
    /// box whose query still applies offered no way to dismiss it without a click in it first. A
    /// box without a query icon, a plain field, keeps WinUI's behavior. WinUI also ignores a click
    /// on the button without the focus, so a click clears the text here (`hook_clear_button`).
    ///
    /// Hooked once the templates have applied, as `keep_closed_suggestions_out_of_bounds` is, and
    /// then never again. The handlers hold the box weakly, and their revokers go with the object
    /// (`release_object`).
    fn keep_clear_button_shown(&mut self, object: ObjectId) -> Result<(), WinUiError> {
        let element = self.ui_element(object)?;
        let weak = element.cast::<native::AutoSuggestBox>()?.downgrade()?;
        let handlers = Rc::new(RefCell::new(None));
        let hook = Rc::new(move || {
            // Read and released before hooking: showing the button may raise this again.
            let hooked = handlers.borrow().is_some();
            if !hooked
                && let Some(suggest_box) = weak.upgrade()
                && let Some(hooks) = hook_clear_button(&suggest_box)
            {
                handlers.replace(Some(hooks));
            }
        });
        let framework = element.cast::<native::IFrameworkElement>()?;
        let on_loaded = Rc::clone(&hook);
        let loaded = framework.Loaded(move |_, _| on_loaded())?;
        let size = framework.SizeChanged(move |_, _| hook())?;
        self.clear_buttons.insert(object, (loaded, size));
        Ok(())
    }

    /// Drops all adapter state for an object whose handle was just removed. Destroy, retirement
    /// completion, and replacement all end an object's native lifetime through this path.
    fn release_object(&mut self, object: ObjectId, handle: Handle) -> Result<(), WinUiError> {
        self.release_image(object);
        self.rich_text_links.remove(&object);
        self.resource_override_keys.remove(&object);
        self.controlled_index_selectors.remove(&object);
        self.style_states.remove(&object);
        self.combo_box_drop_downs.remove(&object);
        self.suggestion_popups.remove(&object);
        self.clear_buttons.remove(&object);
        self.virtual_items.remove(&object);
        self.observations
            .retain(|(observed, _), _| *observed != object);
        // Taken out before their completions, the app's code, run.
        let initialization = self.webview_initializations.borrow_mut().remove(&object);
        if let Some(initialization) = initialization {
            for completion in initialization.completions {
                completion.call(Err(IntegrationError::Unavailable));
            }
        }
        let keys = self.webview_keys.borrow_mut().remove(&object);
        if let Some(keys) = keys {
            complete_webview_keys(keys.completions, &Err(IntegrationError::Unavailable));
        }
        self.event_queue
            .feedback
            .borrow_mut()
            .remove_object(object);
        self.event_queue
            .selection_items
            .borrow_mut()
            .retain(|item| item.object != object && item.owner != object);
        match handle {
            Handle::TreeNode(node) => {
                self.tree_node_texts
                    .borrow_mut()
                    .remove(&com_identity(&node.value)?);
            }
            Handle::Data(value) => {
                let id = com_identity(&value)?;
                self.data_items.borrow_mut().remove(&id);
                self.list_hosts.borrow_mut().forget(id);
                self.deferred_content.borrow_mut().end(object);
                self.container_resources.borrow_mut().items.remove(&object);
            }
            Handle::Generated(GeneratedHandle::ContentDialog(dialog)) => {
                self.event_queue
                    .content_dialogs
                    .borrow_mut()
                    .retire(object, *dialog)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn set_image_source(&mut self, object: ObjectId, source: &ImageSource) -> Result<(), WinUiError> {
        let image = self.shared_image(source)?;
        let callback = match self.handles.get(&object) {
            Some(Handle::Generated(GeneratedHandle::Image(control))) => {
                control.value.SetSource(&image.value)?;
                control.invalidate_source_events();
                control.source.set(true);
                let opened = Rc::clone(&control.image_opened);
                let failed = Rc::clone(&control.image_failed);
                let event_queue = Rc::clone(&self.event_queue);
                let callback: Rc<dyn Fn(bool)> = Rc::new(move |success| {
                    let (event, id) = if success {
                        (&opened, EventId::ImageOpened)
                    } else {
                        (&failed, EventId::ImageFailed)
                    };
                    Self::dispatch(event, &event_queue, object, id, None, ());
                });
                Some(callback)
            }
            Some(Handle::Generated(GeneratedHandle::ImageIcon(control))) => {
                control.SetSource(&image.value)?;
                None
            }
            _ => return Err(WinUiError::InvalidObject(object)),
        };
        self.release_image(object);
        let result = callback
            .as_ref()
            .and_then(|callback| image.state.subscribe(callback));
        let replay = callback.as_ref().map(Rc::downgrade);
        self.image_subscriptions.insert(
            object,
            ImageSubscription {
                property: PropertyId::Source,
                image,
                _callback: callback,
            },
        );
        if let (Some(result), Some(replay)) = (result, replay) {
            // Replay a completed load after the current batch applies event handlers.
            let handler = native::DispatcherQueueHandler::new(move || {
                if let Some(callback) = replay.upgrade() {
                    callback(result);
                }
            });
            let accepted = native::DispatcherQueue::GetForCurrentThread()?
                .TryEnqueueWithPriority(native::DispatcherQueuePriority::Normal, &handler)?;
            if !accepted {
                return Err(windows_core::Error::new(
                    native::E_FAIL,
                    "dispatcher rejected image event replay",
                )
                .into());
            }
        }
        Ok(())
    }

    fn replace(&mut self, object: ObjectId, kind: ObjectType) -> Result<(), WinUiError> {
        if self.tooltips.contains_key(&object)
            || self.tooltip_owners.contains_key(&object)
            || self.flyouts.contains_key(&object)
            || self.flyout_owners.contains_key(&object)
            || self.menus.contains_key(&object)
            || self.command_bar_flyouts.contains_key(&object)
            || self.content_dialogs.contains_key(&object)
            || self.content_dialog_owners.contains_key(&object)
        {
            return Err(WinUiError::StillOwned(object));
        }
        let (parent, relation) = self
            .owners
            .get(&object)
            .copied()
            .ok_or(WinUiError::InvalidReplacement(object))?;
        let contract = relation_contract(self.kind(parent)?, relation)?;
        if contract.realization != Realization::Owned
            || contract.child != object_category(kind)
        {
            return Err(WinUiError::InvalidReplacement(object));
        }
        let previous = self.ui_element(object)?;
        let index = match contract.cardinality {
            Cardinality::One => {
                match (self.handle(parent)?, relation) {
                    (Handle::Generated(parent_handle), relation) => {
                        parent_handle
                            .set_content(relation, None)
                            .ok_or(WinUiError::InvalidRelation(parent, relation))??;
                    }
                    (Handle::TreeNode(parent), RelationId::Content) => {
                        let content: IInspectable =
                            windows_reference::IReference::from(parent.text.clone()).into();
                        parent.value.SetContent(&content)?;
                        parent.content = None;
                    }
                    _ => return Err(WinUiError::InvalidRelation(parent, relation)),
                }
                None
            }
            Cardinality::Many => {
                let values = self.owned_collection(parent, relation)?;
                let mut index = 0;
                while index < values.size()? && values.get_at(index)? != previous {
                    index += 1;
                }
                if index == values.size()? {
                    return Err(WinUiError::ChildNotFound(object));
                }
                values.remove_at(index)?;
                Some(index)
            }
        };
        let handle = self
            .handles
            .remove(&object)
            .ok_or(WinUiError::MissingObject(object))?;
        self.release_object(object, handle)?;
        self.create(object, kind)?;
        let replacement = self.ui_element(object)?;
        if let Some(index) = index {
            self.owned_collection(parent, relation)?
                .insert_at(index, &replacement)?;
        } else {
            match (self.handle(parent)?, relation) {
                (Handle::Generated(parent_handle), relation) => {
                    parent_handle
                        .set_content(relation, Some(&replacement))
                        .ok_or(WinUiError::InvalidRelation(parent, relation))??;
                }
                (Handle::TreeNode(parent), RelationId::Content) => {
                    parent.value.SetContent(&replacement)?;
                    parent.content = Some(object);
                }
                _ => return Err(WinUiError::InvalidRelation(parent, relation)),
            }
        }
        self.event_queue.events.borrow_mut().retain(|event| {
            event
                .event
                .as_ref()
                .is_none_or(|event| event.object != object)
                && event.observation.as_ref().is_none_or(|observation| {
                    !matches!(
                        observation,
                        Observation::SetProperty {
                            object: observed,
                            ..
                        } | Observation::SetSelection {
                            object: observed,
                            ..
                        } if *observed == object
                    )
                })
        });
        self.event_queue.feedback.borrow_mut().remove_object(object);
        Ok(())
    }
}

/// Constrains the first `Popup` in `root`'s visual tree (a ComboBox template's drop-down) to the
/// root's bounds, so it doesn't open as a window of its own (`keep_drop_down_in_window`). Whether
/// one was found. A failure to set it is ignored, not reported: WinUI can't constrain a popup
/// once it has been shown in a window, and that drop-down then stays as WinUI made it, which is
/// no reason to end the app.
fn constrain_popup_to_root_bounds(root: &native::DependencyObject) -> bool {
    let Some(popup) = first_popup(root) else {
        return false;
    };
    let _ = popup.SetShouldConstrainToRootBounds(true);
    true
}

/// The first `Popup` in `root`'s visual tree (a template's drop-down), if it has one yet.
fn first_popup(root: &native::DependencyObject) -> Option<native::IPopup> {
    let count = native::VisualTreeHelper::GetChildrenCount(root).ok()?;
    for index in 0..count {
        let Ok(child) = native::VisualTreeHelper::GetChild(root, index) else {
            continue;
        };
        if let Ok(popup) = child.cast::<native::IPopup>() {
            return Some(popup);
        }
        if let Some(popup) = first_popup(&child) {
            return Some(popup);
        }
    }
    None
}

/// Shows or collapses `popup`'s content (`keep_closed_suggestions_out_of_bounds`), only once both
/// of its handlers are registered (`hook_suggestion_popup`). Ignored when it has none or WinUI
/// refuses: the bounds then stay as WinUI keeps them.
fn show_popup_content(popup: &native::IPopup, shown: bool) {
    if let Ok(child) = popup.Child().and_then(|child| child.cast::<native::IUIElement>()) {
        let _ = child.SetVisibility(if shown {
            native::Visibility::Visible
        } else {
            native::Visibility::Collapsed
        });
    }
}

/// Hooks AutoSuggestBox `root`'s suggestion popup (`keep_closed_suggestions_out_of_bounds`), once
/// its template has applied: as it opens or closes, its content is shown or collapsed to match
/// whether it is open then, so an event out of step with the popup can't leave an open list
/// collapsed. Both handlers are registered first, then the content set to match the popup now. If
/// a registration fails, the content stays as WinUI had it (an `Opened` already registered is
/// revoked as its revoker drops), and this is None, as it is while the template has no popup yet.
fn hook_suggestion_popup(
    root: &native::DependencyObject,
) -> Option<(windows_core::EventRevoker, windows_core::EventRevoker)> {
    let popup = first_popup(root)?;
    let opened = popup
        .Opened(|sender, _| {
            // The sender, not a clone: a handler holding its own popup would keep both alive.
            if let Some(popup) = sender.as_ref().and_then(|sender| sender.cast::<native::IPopup>().ok()) {
                show_popup_content(&popup, popup.IsOpen().unwrap_or(true));
            }
        })
        .ok()?;
    let closed = popup
        .Closed(|sender, _| {
            // The sender, not a clone: a handler holding its own popup would keep both alive.
            if let Some(popup) = sender.as_ref().and_then(|sender| sender.cast::<native::IPopup>().ok()) {
                show_popup_content(&popup, popup.IsOpen().unwrap_or(true));
            }
        })
        .ok()?;
    show_popup_content(&popup, popup.IsOpen().unwrap_or(false));
    Some((opened, closed))
}

/// Hooks AutoSuggestBox `suggest_box`'s text field (`keep_clear_button_shown`), once its template
/// and the field's own have applied: whenever its text changes, by typing or from code, the clear
/// button is shown or collapsed to match. A click on the button empties the field: WinUI's own
/// handler does so only while the field has the focus, and then this one finds it empty already.
/// WinUI takes the text cleared here as typed and opens the suggestion list if it still has rows,
/// and without the focus nothing would close it again, so that change closes it.
/// None while either template is still to come.
fn hook_clear_button(
    suggest_box: &native::AutoSuggestBox,
) -> Option<(windows_core::EventRevoker, windows_core::EventRevoker)> {
    let root = suggest_box.cast::<native::DependencyObject>().ok()?;
    let field = first_descendant(&root, &|child| child.cast::<native::ITextBox>().ok())?;
    let button = clear_button(&field)?.cast::<native::IButtonBase>().ok()?;
    // Weakly: the box's template holds the field, and the field's the button.
    let weak_field = field.downgrade().ok()?;
    let weak_box = suggest_box.downgrade().ok()?;
    let emptied = Rc::new(Cell::new(false));
    let emptying = Rc::clone(&emptied);
    let clicked = button
        .Click(move |_, _| {
            if let Some(field) = weak_field.upgrade()
                && weak_box.upgrade().is_some_and(|suggest_box| suggest_box.QueryIcon().is_ok())
                && field.Text().is_ok_and(|text| !text.is_empty())
            {
                emptying.set(true);
                if field.SetText("").is_err() {
                    emptying.set(false);
                }
            }
        })
        .ok()?;
    let weak = suggest_box.downgrade().ok()?;
    let changed = field
        .TextChanged(move |sender, _| {
            // The sender, not a clone: a handler holding its own field would keep both alive.
            if let Some(field) = sender.as_ref().and_then(|sender| sender.cast::<native::ITextBox>().ok())
                && let Some(suggest_box) = weak.upgrade()
            {
                if emptied.take() {
                    let _ = suggest_box.SetIsSuggestionListOpen(false);
                }
                show_clear_button(&suggest_box, &field);
            }
        })
        .ok()?;
    show_clear_button(suggest_box, &field);
    Some((changed, clicked))
}

/// Shows the clear button in `field` while `suggest_box` has a query icon and `field` holds text.
/// Only the button's own Visibility is set: WinUI's `ButtonVisible` state animates over it while
/// the field has the focus, and it applies again when that state ends, on losing the focus.
/// Ignored when WinUI refuses: the button then stays as WinUI keeps it.
fn show_clear_button(suggest_box: &native::AutoSuggestBox, field: &native::ITextBox) {
    let shown = suggest_box.QueryIcon().is_ok() && field.Text().is_ok_and(|text| !text.is_empty());
    if let Some(button) = clear_button(field) {
        let _ = button.SetVisibility(if shown {
            native::Visibility::Visible
        } else {
            native::Visibility::Collapsed
        });
    }
}

/// The clear button in `field`'s template (`DeleteButton`, a part name WinUI documents).
fn clear_button(field: &native::ITextBox) -> Option<native::IUIElement> {
    let root = field.cast::<native::DependencyObject>().ok()?;
    first_descendant(&root, &|child| {
        let name = child.cast::<native::IFrameworkElement>().ok()?.Name().ok()?;
        (name == "DeleteButton").then(|| child.cast().ok()).flatten()
    })
}

/// The first of `root`'s visual descendants, depth first, that `pick` takes.
fn first_descendant<T>(
    root: &native::DependencyObject,
    pick: &dyn Fn(&native::DependencyObject) -> Option<T>,
) -> Option<T> {
    let count = native::VisualTreeHelper::GetChildrenCount(root).ok()?;
    for index in 0..count {
        let Ok(child) = native::VisualTreeHelper::GetChild(root, index) else {
            continue;
        };
        if let Some(found) = pick(&child).or_else(|| first_descendant(&child, pick)) {
            return Some(found);
        }
    }
    None
}

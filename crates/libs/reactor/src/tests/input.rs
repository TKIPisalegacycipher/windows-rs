use super::*;

#[test]
fn pointer_event_payload_round_trips_through_recording_protocol() {
    let received = Rc::new(RefCell::new(None));
    let received_for_callback = Rc::clone(&received);
    let callback = Callback::new(move |value| {
        *received_for_callback.borrow_mut() = Some(value);
    });
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(Border::new().on_pointer_released(callback.clone()))
        .unwrap();
    let border = runtime.graph().root().unwrap();
    let payload = PointerEventInfo {
        x: 12.5,
        y: 24.5,
        window_x: 112.5,
        window_y: 224.5,
        width: 300.0,
        height: 40.0,
        pointer_id: 42,
        modifiers: InputModifiers::CONTROL,
        capture_succeeded: None,
        is_captured: true,
        is_left_button_pressed: false,
        is_right_button_pressed: true,
        is_middle_button_pressed: false,
        timestamp_us: 1_200_000,
    };
    runtime.adapter_mut().queue_event(EventDispatch::new(
        border,
        EventId::PointerReleased,
        EventValue::PointerEventInfo(callback),
        EventPayload::PointerEventInfo(payload),
    ));

    assert_eq!(runtime.dispatch_native_events().unwrap(), 1);

    assert_eq!(*received.borrow(), Some(payload));
    assert!(
        event_contracts(ObjectType::Border).contains(&EventContract {
            id: EventId::PointerReleased,
            value: ValueType::PointerEventInfo,
        })
    );
}

#[test]
fn pointer_event_info_reports_element_size() {
    let info = PointerEventInfo::default();
    assert_eq!(info.width, 0.0);
    assert_eq!(info.height, 0.0);

    let sized = PointerEventInfo {
        width: 320.0,
        ..info
    };
    assert_ne!(info, sized);
    assert_ne!(
        sized,
        PointerEventInfo {
            height: 320.0,
            ..info
        }
    );
}

#[test]
fn pointer_policy_records_set_and_clear() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            Border::new()
                .capture_pointer_on_press(true)
                .focus_on_pointer_release(true),
        )
        .unwrap();
    let border = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(border)
            .unwrap()
            .contains(&Property {
                id: PropertyId::CapturePointerOnPress,
                value: PropertyValue::Bool(true),
            })
    );
    assert!(
        runtime
            .graph()
            .properties(border)
            .unwrap()
            .contains(&Property {
                id: PropertyId::FocusOnPointerRelease,
                value: PropertyValue::Bool(true),
            })
    );

    let mutations = runtime.update(Border::new()).unwrap();
    assert!(mutations.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == border
                && set.is_empty()
                && clear.as_ref()
                    == [
                        PropertyId::CapturePointerOnPress,
                        PropertyId::FocusOnPointerRelease
                    ]
    )));
}

#[test]
fn routed_keyboard_payloads_preserve_the_handled_result() {
    let key = KeyEventInfo {
        key: VirtualKey::ENTER,
        original_key: VirtualKey::ENTER,
        status: PhysicalKeyStatus::default(),
        modifiers: InputModifiers::CONTROL,
    };
    let character = CharacterEventInfo {
        character: b'A' as u16,
        status: PhysicalKeyStatus::default(),
        modifiers: InputModifiers::SHIFT,
    };
    let key_callback = RoutedCallback::new(move |value| value == key);
    let character_callback = RoutedCallback::new(move |value| value == character);
    assert!(key_callback.call(key));
    assert!(character_callback.call(character));

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            Border::new()
                .on_preview_key_down(key_callback.clone())
                .on_character_received(character_callback.clone()),
        )
        .unwrap();
    let border = runtime.graph().root().unwrap();
    runtime.adapter_mut().queue_event(EventDispatch::new(
        border,
        EventId::PreviewKeyDown,
        EventValue::KeyEventInfo(key_callback),
        EventPayload::KeyEventInfo(key),
    ));
    runtime.adapter_mut().queue_event(EventDispatch::new(
        border,
        EventId::CharacterReceived,
        EventValue::CharacterEventInfo(character_callback),
        EventPayload::CharacterEventInfo(character),
    ));
    assert_eq!(runtime.dispatch_native_events().unwrap(), 2);
}

#[test]
fn pointer_wheel_payload_preserves_the_handled_result() {
    let wheel = PointerWheelEventInfo {
        x: 12.5,
        y: 24.5,
        window_x: 112.5,
        window_y: 224.5,
        delta: -120,
        is_horizontal: false,
        modifiers: InputModifiers::CONTROL,
    };
    let received = Rc::new(RefCell::new(Vec::new()));
    let values = Rc::clone(&received);
    let callback = RoutedCallback::new(move |value: PointerWheelEventInfo| {
        values.borrow_mut().push(value);
        !value.is_horizontal
    });
    let sideways = PointerWheelEventInfo {
        is_horizontal: true,
        ..wheel
    };
    assert!(callback.call(wheel));
    assert!(!callback.call(sideways));

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(Border::new().on_pointer_wheel_changed(callback.clone()))
        .unwrap();
    let border = runtime.graph().root().unwrap();
    runtime.adapter_mut().queue_event(EventDispatch::new(
        border,
        EventId::PointerWheelChanged,
        EventValue::PointerWheelEventInfo(callback),
        EventPayload::PointerWheelEventInfo(wheel),
    ));
    assert_eq!(runtime.dispatch_native_events().unwrap(), 1);
    assert_eq!(*received.borrow(), [wheel, sideways, wheel]);
}

#[test]
fn focus_payloads_round_trip_through_recording_protocol() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let callback = {
        let values = Rc::clone(&values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let got = FocusEventInfo {
        state: ElementFocusState::Keyboard,
        is_direct: true,
    };
    let lost = FocusEventInfo {
        state: ElementFocusState::Unfocused,
        is_direct: false,
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            Border::new()
                .on_got_focus(callback.clone())
                .on_lost_focus(callback.clone()),
        )
        .unwrap();
    let border = runtime.graph().root().unwrap();
    for (event, value) in [(EventId::GotFocus, got), (EventId::LostFocus, lost)] {
        runtime.adapter_mut().queue_event(EventDispatch::new(
            border,
            event,
            EventValue::FocusEventInfo(callback.clone()),
            EventPayload::FocusEventInfo(value),
        ));
    }
    assert_eq!(runtime.dispatch_native_events().unwrap(), 2);
    assert_eq!(&*values.borrow(), &[got, lost]);
}

#[test]
fn auto_suggest_box_focus_payloads_round_trip_through_recording_protocol() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let callback = {
        let values = Rc::clone(&values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let got = FocusEventInfo {
        state: ElementFocusState::Keyboard,
        is_direct: false,
    };
    let lost = FocusEventInfo {
        state: ElementFocusState::Unfocused,
        is_direct: true,
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            AutoSuggestBox::new()
                .on_got_focus(callback.clone())
                .on_lost_focus(callback.clone()),
        )
        .unwrap();
    let object = runtime.graph().root().unwrap();
    for id in [EventId::GotFocus, EventId::LostFocus] {
        assert!(
            event_contracts(ObjectType::AutoSuggestBox).contains(&EventContract {
                id,
                value: ValueType::FocusEventInfo,
            })
        );
    }
    for (event, value) in [(EventId::GotFocus, got), (EventId::LostFocus, lost)] {
        runtime.adapter_mut().queue_event(EventDispatch::new(
            object,
            event,
            EventValue::FocusEventInfo(callback.clone()),
            EventPayload::FocusEventInfo(value),
        ));
    }
    assert_eq!(runtime.dispatch_native_events().unwrap(), 2);
    assert_eq!(&*values.borrow(), &[got, lost]);
}

#[test]
fn button_double_tap_reaches_its_callback() {
    let tapped = Rc::new(RefCell::new(0));
    let callback = {
        let tapped = Rc::clone(&tapped);
        Callback::new(move |()| *tapped.borrow_mut() += 1)
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(Button::new().on_double_tapped(callback.clone()))
        .unwrap();
    let button = runtime.graph().root().unwrap();
    assert!(
        event_contracts(ObjectType::Button).contains(&EventContract {
            id: EventId::DoubleTapped,
            value: ValueType::Unit,
        })
    );
    runtime.adapter_mut().queue_event(EventDispatch::new(
        button,
        EventId::DoubleTapped,
        EventValue::Unit(callback),
        EventPayload::Unit,
    ));
    assert_eq!(runtime.dispatch_native_events().unwrap(), 1);
    assert_eq!(*tapped.borrow(), 1);
}

#[test]
fn navigation_view_item_reports_focus_and_takes_focus_through_its_reference() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let callback = {
        let values = Rc::clone(&values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let got = FocusEventInfo {
        state: ElementFocusState::Keyboard,
        is_direct: true,
    };
    let lost = FocusEventInfo {
        state: ElementFocusState::Unfocused,
        is_direct: false,
    };
    let reference = ElementRef::<NavigationViewItem>::new();
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            NavigationViewItem::new()
                .element_ref(&reference)
                .on_got_focus(callback.clone())
                .on_lost_focus(callback.clone()),
        )
        .unwrap();
    let object = runtime.graph().root().unwrap();
    for id in [EventId::GotFocus, EventId::LostFocus] {
        assert!(
            event_contracts(ObjectType::NavigationViewItem).contains(&EventContract {
                id,
                value: ValueType::FocusEventInfo,
            })
        );
    }
    for (event, value) in [(EventId::GotFocus, got), (EventId::LostFocus, lost)] {
        runtime.adapter_mut().queue_event(EventDispatch::new(
            object,
            event,
            EventValue::FocusEventInfo(callback.clone()),
            EventPayload::FocusEventInfo(value),
        ));
    }
    assert_eq!(runtime.dispatch_native_events().unwrap(), 2);
    assert_eq!(&*values.borrow(), &[got, lost]);

    assert_eq!(reference.get(), Some(object));
    assert!(reference.request_focus());
    runtime.dispatch_native_events().unwrap();
    assert!(matches!(
        runtime.adapter().imperatives(),
        [ImperativeRequest::Focus { object: focused, .. }] if *focused == object
    ));
}

#[test]
fn drag_drop_policy_and_payloads_round_trip_through_recording_protocol() {
    let policy = DragDropPolicy::new()
        .storage_items(DragDropAction::new(DragDropOperation::Move))
        .text(DragDropAction::new(DragDropOperation::Copy).caption("Copy text"));
    let drag_values = Rc::new(RefCell::new(Vec::new()));
    let dropped_values = Rc::new(RefCell::new(Vec::new()));
    let drag_callback = {
        let values = Rc::clone(&drag_values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let drop_callback = {
        let values = Rc::clone(&dropped_values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            Border::new()
                .drop_policy(policy.clone())
                .on_drag_enter(drag_callback.clone())
                .on_drag_over(drag_callback.clone())
                .on_drop(drop_callback.clone()),
        )
        .unwrap();
    let border = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(border)
            .unwrap()
            .contains(&Property {
                id: PropertyId::DropPolicy,
                value: PropertyValue::DragDropPolicy(Rc::new(policy)),
            })
    );
    for (event, value) in [
        (EventId::DragEnter, DragKind::Text),
        (EventId::DragOver, DragKind::StorageItems),
    ] {
        runtime.adapter_mut().queue_event(EventDispatch::new(
            border,
            event,
            EventValue::DragKind(drag_callback.clone()),
            EventPayload::DragKind(value),
        ));
    }
    let dropped = DroppedData::Text("value".to_string());
    runtime.adapter_mut().queue_event(EventDispatch::new(
        border,
        EventId::Drop,
        EventValue::DroppedData(drop_callback),
        EventPayload::DroppedData(dropped.clone()),
    ));

    assert_eq!(runtime.dispatch_native_events().unwrap(), 3);
    assert_eq!(
        &*drag_values.borrow(),
        &[DragKind::Text, DragKind::StorageItems]
    );
    assert_eq!(&*dropped_values.borrow(), &[dropped]);

    let mutations = runtime.update(Border::new()).unwrap();
    assert!(mutations.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == border
                && set.is_empty()
                && clear.as_ref() == [PropertyId::DropPolicy]
    )));
}

#[test]
fn drag_drop_policy_takes_other_data_only_through_a_private_format() {
    let policy = DragDropPolicy::new().text(DragDropAction::new(DragDropOperation::Copy));
    assert_eq!(policy.action(DragKind::Other), None);
    assert_eq!(policy.action(DragKind::Unsupported), None);
    assert_eq!(
        policy.resolve(DragKind::Other, |_| false),
        (DragKind::Other, None)
    );
}

#[test]
fn drag_drop_policy_private_format_wins_over_the_data_kind() {
    let own = DragDropAction::new(DragDropOperation::Copy).caption("Move here");
    let policy = DragDropPolicy::new().format("App.Items", own.clone());
    // The app's own drag, whatever XAML makes of its other formats.
    for kind in [DragKind::StorageItems, DragKind::Text, DragKind::Other] {
        assert_eq!(
            policy.resolve(kind, |name| name == "App.Items"),
            (DragKind::Other, Some(&own))
        );
    }
    // Another drag: only the kind's own action, here none.
    assert_eq!(
        policy.resolve(DragKind::StorageItems, |_| false),
        (DragKind::StorageItems, None)
    );
    let files = DragDropAction::new(DragDropOperation::Move);
    let policy = policy.storage_items(files.clone());
    assert_eq!(
        policy.resolve(DragKind::StorageItems, |_| false),
        (DragKind::StorageItems, Some(&files))
    );
}

#[test]
fn drag_drop_policy_hides_the_image_of_the_formats_it_names() {
    let policy = DragDropPolicy::new().hide_image("App.Items");
    assert!(policy.hides_image(|name| name == "App.Items"));
    assert!(!policy.hides_image(|_| false));
    assert!(!DragDropPolicy::new().hides_image(|_| true));
}

#[test]
fn pointer_motion_events_use_the_shared_typed_payload() {
    let received = Rc::new(RefCell::new(Vec::new()));
    let callback = |event| {
        let received = Rc::clone(&received);
        Callback::new(move |_: PointerEventInfo| received.borrow_mut().push(event))
    };
    let moved = callback(EventId::PointerMoved);
    let entered = callback(EventId::PointerEntered);
    let exited = callback(EventId::PointerExited);
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            Border::new()
                .on_pointer_moved(moved.clone())
                .on_pointer_entered(entered.clone())
                .on_pointer_exited(exited.clone()),
        )
        .unwrap();
    let border = runtime.graph().root().unwrap();
    for (event, callback) in [
        (EventId::PointerMoved, moved),
        (EventId::PointerEntered, entered),
        (EventId::PointerExited, exited),
    ] {
        runtime.adapter_mut().queue_event(EventDispatch::new(
            border,
            event,
            EventValue::PointerEventInfo(callback),
            EventPayload::PointerEventInfo(PointerEventInfo::default()),
        ));
    }

    assert_eq!(runtime.dispatch_native_events().unwrap(), 3);
    assert_eq!(
        &*received.borrow(),
        &[
            EventId::PointerMoved,
            EventId::PointerEntered,
            EventId::PointerExited
        ]
    );
}

/// Upstream's `stale_pointer_event_does_not_reach_replacement_callback`, inverted (Okojo#2173): a
/// pointer event the adapter holds (`EventDispatch::held`), queued before a render replaced its
/// callback, reaches the callback it was raised under, not the replacement. A dispatch that
/// isn't held keeps upstream's rule: dropped.
#[test]
fn stale_held_pointer_event_reaches_the_callback_it_was_raised_under() {
    let (mut runtime, border, first, first_count, second, second_count) = released_twice(true);
    let mut active = runtime.next_native_event().unwrap().unwrap();
    active.invoke();
    runtime
        .update(Border::new().on_pointer_released(second))
        .unwrap();
    drop(active);

    assert_eq!(runtime.dispatch_native_events().unwrap(), 1);
    assert_eq!(first_count.get(), 2);
    assert_eq!(second_count.get(), 0);
    let _ = (border, first);
}

/// `EventDispatch::held` marks only the pointer events and menu item clicks: on any other it
/// changes nothing.
#[test]
fn only_a_pointer_or_menu_item_dispatch_can_be_held() {
    let object = ObjectId::test(1);
    let click = EventDispatch::new(
        object,
        EventId::Click,
        EventValue::Unit(Callback::new(|_: ()| {})),
        EventPayload::Unit,
    );
    assert_eq!(click.clone().held(), click);
    for event in [
        EventId::PointerPressed,
        EventId::PointerMoved,
        EventId::PointerReleased,
        EventId::PointerEntered,
        EventId::PointerExited,
        EventId::PointerCaptureLost,
        EventId::PointerCanceled,
    ] {
        assert!(EventDispatch::holds_callback(event), "{event:?}");
    }
    assert!(!EventDispatch::holds_callback(EventId::Click));
    let menu_click = EventDispatch::new(
        object,
        EventId::MenuItemInvoked,
        EventValue::Key(Callback::new(|_: Key| {})),
        EventPayload::Key(Key::from("a")),
    );
    assert_ne!(menu_click.clone().held(), menu_click);
    assert!(
        !EventDispatch::holds_callback(EventId::MenuItemInvoked),
        "an adapter doesn't hold a menu click's callback as it is queued"
    );
}

#[test]
fn stale_unheld_event_does_not_reach_replacement_callback() {
    let (mut runtime, _, _, first_count, second, second_count) = released_twice(false);
    let mut active = runtime.next_native_event().unwrap().unwrap();
    active.invoke();
    runtime
        .update(Border::new().on_pointer_released(second))
        .unwrap();
    drop(active);

    assert_eq!(runtime.dispatch_native_events().unwrap(), 0);
    assert_eq!(first_count.get(), 1);
    assert_eq!(second_count.get(), 0);
}

/// A held pointer event is still dropped once its handler is removed, or its element is gone.
#[test]
fn held_pointer_event_is_dropped_once_its_handler_or_element_is_gone() {
    let (mut runtime, _, _, first_count, _, _) = released_twice(true);
    let mut active = runtime.next_native_event().unwrap().unwrap();
    active.invoke();
    runtime.update(Border::new()).unwrap();
    drop(active);
    assert_eq!(runtime.dispatch_native_events().unwrap(), 0);
    assert_eq!(first_count.get(), 1, "the handler was removed");

    // A border in a panel, rendered away while a held release for it waits.
    let count = Rc::new(Cell::new(0));
    let count_for_callback = Rc::clone(&count);
    let released = Callback::new(move |_: PointerEventInfo| {
        count_for_callback.set(count_for_callback.get() + 1);
    });
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(StackPanel::new().children([Border::new()
            .on_pointer_released(released.clone())
            .into()]))
        .unwrap();
    let panel = runtime.graph().root().unwrap();
    let border = runtime.graph().children(panel, RelationId::Children).unwrap()[0];
    for _ in 0..2 {
        runtime.adapter_mut().queue_event(
            EventDispatch::new(
                border,
                EventId::PointerReleased,
                EventValue::PointerEventInfo(released.clone()),
                EventPayload::PointerEventInfo(PointerEventInfo::default()),
            )
            .held(),
        );
    }
    let mut active = runtime.next_native_event().unwrap().unwrap();
    active.invoke();
    runtime.update(StackPanel::new()).unwrap();
    drop(active);
    assert_eq!(runtime.dispatch_native_events().unwrap(), 0);
    assert_eq!(count.get(), 1, "the element is gone");
}

/// A runtime showing a `Border` whose `on_pointer_released` is `first`, with two releases queued
/// for it (held or not), and the two callbacks' counts.
#[allow(clippy::type_complexity)]
fn released_twice(
    held: bool,
) -> (
    Runtime<RecordingAdapter>,
    ObjectId,
    Callback<PointerEventInfo>,
    Rc<Cell<u32>>,
    Callback<PointerEventInfo>,
    Rc<Cell<u32>>,
) {
    let first_count = Rc::new(Cell::new(0));
    let first_count_for_callback = Rc::clone(&first_count);
    let first = Callback::new(move |_: PointerEventInfo| {
        first_count_for_callback.set(first_count_for_callback.get() + 1);
    });
    let second_count = Rc::new(Cell::new(0));
    let second_count_for_callback = Rc::clone(&second_count);
    let second = Callback::new(move |_: PointerEventInfo| {
        second_count_for_callback.set(second_count_for_callback.get() + 1);
    });
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(Border::new().on_pointer_released(first.clone()))
        .unwrap();
    let border = runtime.graph().root().unwrap();
    for _ in 0..2 {
        let dispatch = EventDispatch::new(
            border,
            EventId::PointerReleased,
            EventValue::PointerEventInfo(first.clone()),
            EventPayload::PointerEventInfo(PointerEventInfo::default()),
        );
        runtime
            .adapter_mut()
            .queue_event(if held { dispatch.held() } else { dispatch });
    }
    (runtime, border, first, first_count, second, second_count)
}

#[test]
fn hit_testing_records_set_and_clear() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(TextBlock::new().text("a").is_hit_test_visible(false))
        .unwrap();
    let text = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(text)
            .unwrap()
            .contains(&Property {
                id: PropertyId::IsHitTestVisible,
                value: PropertyValue::Bool(false),
            })
    );

    let mutations = runtime.update(TextBlock::new().text("a")).unwrap();
    assert!(mutations.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == text
                && set.is_empty()
                && clear.as_ref() == [PropertyId::IsHitTestVisible]
    )));
}

#[test]
fn cursor_records_set_and_clear() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(Border::new().cursor(InputSystemCursorShape::SizeWestEast))
        .unwrap();
    let border = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(border)
            .unwrap()
            .contains(&Property {
                id: PropertyId::Cursor,
                value: PropertyValue::Enum {
                    kind: "InputSystemCursorShape",
                    variant: "SizeWestEast",
                },
            })
    );

    let mutations = runtime.update(Border::new()).unwrap();
    assert!(mutations.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == border
                && set.is_empty()
                && clear.as_ref() == [PropertyId::Cursor]
    )));
}

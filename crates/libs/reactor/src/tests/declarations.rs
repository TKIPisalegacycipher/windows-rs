use super::*;

#[test]
fn font_icon_font_size_requires_finite_positive_values() {
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(std::panic::catch_unwind(|| FontIcon::new().font_size(value)).is_err());
    }
    FontIcon::new().font_size(16.0);
}

#[test]
fn flow_layout_line_height_requires_finite_positive_values() {
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(std::panic::catch_unwind(|| FlowLayout::new(value)).is_err());
    }
    FlowLayout::new(22.0);
}

#[test]
fn flow_layout_spacing_rejects_negative() {
    assert!(std::panic::catch_unwind(|| FlowLayout::new(22.0).min_item_spacing(-1.0)).is_err());
    FlowLayout::new(22.0)
        .min_item_spacing(4.0)
        .line_spacing(4.0);
}

#[test]
fn flow_pack_wraps_greedily_and_centres_vertically() {
    let sizes = [(40.0, 20.0), (50.0, 24.0), (30.0, 20.0), (60.0, 10.0)];
    let (positions, total) = flow_pack(&sizes, 100.0, 4.0, 2.0, 22.0);
    // Line 1: 40 + 4 + 50 = 94 (30 more would overflow); height 24.
    // Line 2: 30 + 4 + 60 = 94; height 22.
    assert_eq!(
        positions,
        vec![(0.0, 2.0), (44.0, 0.0), (0.0, 27.0), (34.0, 32.0)]
    );
    assert_eq!(total, (94.0, 48.0));
}

#[test]
fn flow_pack_puts_an_oversize_item_alone_on_a_clamped_line() {
    let sizes = [(30.0, 20.0), (500.0, 20.0), (30.0, 20.0)];
    let (positions, total) = flow_pack(&sizes, 100.0, 4.0, 0.0, 20.0);
    assert_eq!(positions, vec![(0.0, 0.0), (0.0, 20.0), (0.0, 40.0)]);
    assert_eq!(total, (100.0, 60.0));
}

#[test]
fn flow_pack_handles_no_items() {
    let (positions, total) = flow_pack(&[], 100.0, 4.0, 2.0, 22.0);
    assert!(positions.is_empty());
    assert_eq!(total, (0.0, 0.0));
}

#[test]
fn flow_pack_infinite_width_is_one_line() {
    let sizes = [(400.0, 20.0), (500.0, 20.0), (600.0, 20.0)];
    let (positions, total) = flow_pack(&sizes, f64::INFINITY, 4.0, 2.0, 22.0);
    assert_eq!(positions, vec![(0.0, 1.0), (404.0, 1.0), (908.0, 1.0)]);
    assert_eq!(total, (1508.0, 22.0));
}

#[test]
fn items_repeater_layout_records_flow_layout() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            ItemsRepeater::new()
                .layout(FlowLayout::new(22.0).min_item_spacing(4.0))
                .item("a", TextBlock::new().text("a")),
        )
        .unwrap();
}

#[test]
fn text_block_alignment_shares_the_text_box_contract_and_clears() {
    assert_eq!(
        property_contract(ObjectType::TextBlock, PropertyId::TextAlignment),
        property_contract(ObjectType::TextBox, PropertyId::TextAlignment)
    );
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(TextBlock::new().text_alignment(TextAlignment::Center))
        .unwrap();
    let root = runtime.graph().root().unwrap();
    assert!(
        runtime
            .update(TextBlock::new().text_alignment(TextAlignment::Center))
            .unwrap()
            .is_empty()
    );
    let mutations = runtime
        .update(TextBlock::new().text_alignment(TextAlignment::Right))
        .unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object, set, clear }]
            if *object == root && clear.is_empty()
                && set.as_ref() == [Property {
                    id: PropertyId::TextAlignment,
                    value: TextAlignment::Right.property_value(),
                }]
    ));
    let mutations = runtime.update(TextBlock::new()).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object, set, clear }]
            if *object == root && set.is_empty() && clear.as_ref() == [PropertyId::TextAlignment]
    ));
    assert!(runtime.update(TextBlock::new()).unwrap().is_empty());
}

#[test]
fn number_box_small_change_requires_finite_values() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(std::panic::catch_unwind(|| NumberBox::new().small_change(value)).is_err());
    }
    for value in [-0.5, 0.0, 0.25, 2.0] {
        NumberBox::new().small_change(value);
    }
}

#[test]
fn calendar_date_properties_order_update_and_clear() {
    let min = DateTime::from_unix_secs(1_700_000_000);
    let max = DateTime::from_unix_secs(1_800_000_000);
    let date = DateTime::from_unix_secs(1_750_000_000);
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            CalendarDatePicker::new()
                .date(date)
                .max_date(max)
                .min_date(min),
        )
        .unwrap();
    let root = runtime.graph().root().unwrap();
    assert_eq!(
        runtime.graph().properties(root).unwrap(),
        [
            Property {
                id: PropertyId::MinDate,
                value: PropertyValue::DateTime(min),
            },
            Property {
                id: PropertyId::MaxDate,
                value: PropertyValue::DateTime(max),
            },
            Property {
                id: PropertyId::Date,
                value: PropertyValue::OptionalDateTime(Some(date)),
            },
        ]
    );
    assert!(
        runtime
            .update(
                CalendarDatePicker::new()
                    .min_date(min)
                    .max_date(max)
                    .date(Some(date))
            )
            .unwrap()
            .is_empty()
    );
    let mutations = runtime
        .update(CalendarDatePicker::new().date(None))
        .unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object, set, clear }]
            if *object == root
                && set.as_ref() == [Property {
                    id: PropertyId::Date,
                    value: PropertyValue::OptionalDateTime(None),
                }]
                && clear.as_ref() == [PropertyId::MinDate, PropertyId::MaxDate]
    ));
    let mutations = runtime.update(CalendarDatePicker::new()).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object, set, clear }]
            if *object == root && set.is_empty() && clear.as_ref() == [PropertyId::Date]
    ));
    assert!(
        runtime
            .update(CalendarDatePicker::new())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn navigation_view_flags_set_update_and_clear_independently() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    let view = NavigationView::new()
        .is_back_enabled(true)
        .is_pane_visible(false);
    runtime.update(view.clone()).unwrap();
    let root = runtime.graph().root().unwrap();
    assert_eq!(
        runtime.graph().properties(root).unwrap(),
        [
            Property {
                id: PropertyId::IsBackEnabled,
                value: PropertyValue::Bool(true),
            },
            Property {
                id: PropertyId::IsPaneVisible,
                value: PropertyValue::Bool(false),
            },
        ]
    );
    assert!(runtime.update(view).unwrap().is_empty());

    let mutations = runtime
        .update(
            NavigationView::new()
                .is_back_enabled(false)
                .is_pane_visible(true),
        )
        .unwrap();
    assert_eq!(mutations.len(), 1);
    let Mutation::SetProperties { object, set, clear } = &mutations[0] else {
        panic!("expected property mutation");
    };
    assert_eq!(*object, root);
    assert_eq!(
        set.as_ref(),
        [
            Property {
                id: PropertyId::IsBackEnabled,
                value: PropertyValue::Bool(false),
            },
            Property {
                id: PropertyId::IsPaneVisible,
                value: PropertyValue::Bool(true),
            },
        ]
    );
    assert!(clear.is_empty());

    let mutations = runtime
        .update(NavigationView::new().is_pane_visible(true))
        .unwrap();
    assert_eq!(mutations.len(), 1);
    assert!(matches!(
        &mutations[0],
        Mutation::SetProperties { object, set, clear }
            if *object == root && set.is_empty() && clear.as_ref() == [PropertyId::IsBackEnabled]
    ));
    let mutations = runtime.update(NavigationView::new()).unwrap();
    assert_eq!(mutations.len(), 1);
    assert!(matches!(
        &mutations[0],
        Mutation::SetProperties { object, set, clear }
            if *object == root && set.is_empty() && clear.as_ref() == [PropertyId::IsPaneVisible]
    ));
    assert_eq!(runtime.graph().root(), Some(root));
    assert!(runtime.graph().properties(root).unwrap().is_empty());
}

#[test]
fn navigation_view_pane_header_updates_replaces_and_detaches() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    let view = || NavigationView::new().pane_footer("Footer").content("Body");
    runtime.update(view().pane_header("Header")).unwrap();
    let root = runtime.graph().root().unwrap();
    let header = runtime.graph().child(root, RelationId::PaneHeader).unwrap();
    let footer = runtime.graph().child(root, RelationId::PaneFooter).unwrap();
    let content = runtime.graph().child(root, RelationId::Content).unwrap();
    assert_eq!(runtime.graph().kind(header), Some(ObjectType::TextBlock));
    assert!(
        runtime
            .update(view().pane_header("Header"))
            .unwrap()
            .is_empty()
    );

    runtime.update(view().pane_header("Updated")).unwrap();
    assert_eq!(
        runtime.graph().child(root, RelationId::PaneHeader),
        Some(header)
    );
    assert_eq!(
        runtime.graph().properties(header).unwrap(),
        [Property {
            id: PropertyId::Text,
            value: PropertyValue::String("Updated".into()),
        }]
    );
    runtime
        .update(view().pane_header(Button::new().content("Replacement")))
        .unwrap();
    let replacement = runtime.graph().child(root, RelationId::PaneHeader).unwrap();
    assert_ne!(replacement, header);
    assert_eq!(runtime.graph().kind(header), None);
    assert_eq!(runtime.graph().kind(replacement), Some(ObjectType::Button));

    runtime.update(view()).unwrap();
    assert_eq!(runtime.graph().child(root, RelationId::PaneHeader), None);
    assert_eq!(runtime.graph().kind(replacement), None);
    assert_eq!(
        runtime.graph().child(root, RelationId::PaneFooter),
        Some(footer)
    );
    assert_eq!(
        runtime.graph().child(root, RelationId::Content),
        Some(content)
    );
    assert_eq!(runtime.graph().root(), Some(root));
    assert_eq!(runtime.graph().object_count(), 3);
}

#[test]
fn usize_keys_preserve_their_integer_value() {
    assert_eq!(Key::from(7usize), Key::from(7u64));
}

#[test]
fn callbacks_clone_without_clone_payloads() {
    struct Payload(u8);

    let callback = Callback::new(|payload: Payload| assert!(payload.0 < 2));
    let cloned = callback.clone();
    callback.call(Payload(0));
    cloned.call(Payload(1));

    let callback = RoutedCallback::new(|payload: Payload| payload.0 < 2);
    let cloned = callback.clone();
    assert!(callback.call(Payload(0)));
    assert!(cloned.call(Payload(1)));
}

#[test]
fn strings_convert_to_text_visuals() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime.update("Text").unwrap();

    let root = runtime.graph().root().unwrap();
    assert_eq!(runtime.graph().kind(root), Some(ObjectType::TextBlock));
    assert_eq!(
        runtime.graph().properties(root).unwrap(),
        [Property {
            id: PropertyId::Text,
            value: PropertyValue::String(Rc::from("Text")),
        }]
    );
}

#[test]
fn typed_relation_rejects_other_visual_kinds() {
    let contract = relation_contracts(ObjectType::Pivot)
        .iter()
        .find(|contract| contract.id == RelationId::Items)
        .unwrap();
    assert!(relation_accepts(contract, ObjectType::PivotItem));
    assert!(!relation_accepts(contract, ObjectType::Button));
}

#[test]
fn info_bar_mounts_an_action_button_and_content() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            InfoBar::new()
                .title("Sending")
                .action_button(Button::new().content("Undo"))
                .content(ProgressBar::new()),
        )
        .unwrap();
    let root = runtime.graph().root().unwrap();
    let button = runtime
        .graph()
        .child(root, RelationId::ActionButton)
        .unwrap();
    assert_eq!(runtime.graph().kind(button), Some(ObjectType::Button));
    let content = runtime.graph().child(root, RelationId::Content).unwrap();
    assert_eq!(runtime.graph().kind(content), Some(ObjectType::ProgressBar));

    runtime.update(InfoBar::new().title("Sending")).unwrap();
    assert_eq!(runtime.graph().child(root, RelationId::ActionButton), None);
    assert_eq!(runtime.graph().kind(button), None);

    assert_eq!(
        runtime.update(InfoBar::new().action_button(TextBlock::new().text("Undo"))),
        Err(UpdateError::Graph(GraphError::InvalidChildCategory(
            RelationId::ActionButton
        )))
    );
}

#[test]
fn property_contract_enumeration_matches_point_lookup() {
    for kind in ALL_OBJECT_TYPES.iter().copied() {
        let contracts = property_contracts(kind);
        for id in ALL_PROPERTY_IDS.iter().copied() {
            assert_eq!(
                contracts.iter().find(|contract| contract.id == id).copied(),
                property_contract(kind, id),
                "{kind:?}.{id:?}"
            );
        }
        assert!(
            contracts
                .windows(2)
                .all(|pair| property_order(kind, pair[0].id) < property_order(kind, pair[1].id))
        );
    }
    let mut shared_shape = false;
    for (index, left) in ALL_OBJECT_TYPES.iter().copied().enumerate() {
        for right in ALL_OBJECT_TYPES.iter().copied().skip(index + 1) {
            let left = property_contracts(left);
            let right = property_contracts(right);
            if left == right {
                shared_shape = true;
                assert!(std::ptr::eq(left, right));
            }
        }
    }
    assert!(shared_shape);
}

#[test]
fn shared_value_builders_cover_the_public_family() {
    let resources = ResourceOverrides::new()
        .set("AccentFillColorDefaultBrush", Color::rgb(1, 2, 3))
        .set("ControlCornerRadius", CornerRadius::uniform(4.0))
        .set("ControlBorderThemeThickness", Thickness::uniform(1.0));
    let accelerators = KeyAccelerators::new([KeyAccelerator::new(
        AcceleratorKey::Enter,
        AcceleratorModifiers::Control,
        || {},
    )]);

    let _ = Grid::new()
        .background(ThemeBrush::SolidBackground)
        .key_accelerators(accelerators.clone())
        .keyed_children([
            keyed(
                "button",
                Button::new()
                    .background(Color::rgb(4, 5, 6))
                    .resource_overrides(resources)
                    .style(ButtonStyle::Accent)
                    .key_accelerators(accelerators),
            ),
            keyed(
                "link",
                HyperlinkButton::new()
                    .navigate_uri("https://example.com")
                    .unwrap(),
            ),
            keyed(
                "border",
                Border::new()
                    .background(ThemeBrush::CardBackground)
                    .border_brush(ThemeBrush::CardStroke)
                    .opacity_transition(Duration::from_millis(100))
                    .scale(0.95)
                    .scale_transition(Duration::from_millis(120)),
            ),
            keyed(
                "text",
                TextBlock::new()
                    .text("Text")
                    .foreground(ThemeBrush::PrimaryText),
            ),
            keyed(
                "input",
                TextBox::new()
                    .text("Text")
                    .background(Color::rgb(7, 8, 9))
                    .border_brush(ThemeBrush::Accent)
                    .border_thickness(Thickness::uniform(2.0)),
            ),
            keyed(
                "rectangle",
                Rectangle::new()
                    .fill(ThemeBrush::Accent)
                    .stroke(Color::rgb(10, 11, 12)),
            ),
            keyed(
                "ellipse",
                Ellipse::new()
                    .fill(Color::rgb(13, 14, 15))
                    .stroke(ThemeBrush::SystemCritical),
            ),
            keyed("line", Line::new().stroke(ThemeBrush::AccentText)),
            keyed(
                "bitmap",
                BitmapIcon::new()
                    .uri_source("ms-appx:///Assets/icon.png")
                    .unwrap(),
            ),
            keyed("path", PathIcon::new().data("M 0,0 L 8,8")),
        ]);
}

#[test]
fn shared_values_record_set_update_clear_and_unchanged_updates() {
    let resources = ResourceOverrides::new().set("ControlCornerRadius", CornerRadius::uniform(6.0));
    let accelerators = KeyAccelerators::new([KeyAccelerator::new(
        AcceleratorKey::R,
        AcceleratorModifiers::Control,
        || {},
    )]);
    let initial = Button::new()
        .background(ThemeBrush::Accent)
        .resource_overrides(resources.clone())
        .style(ButtonStyle::Subtle)
        .key_accelerators(accelerators.clone());
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime.update(initial.clone()).unwrap();
    let button = runtime.graph().root().unwrap();

    assert!(runtime.update(initial).unwrap().is_empty());
    assert_eq!(
        runtime.graph().properties(button).unwrap(),
        [
            Property {
                id: PropertyId::Background,
                value: PropertyValue::Brush(Brush::Theme(ThemeBrush::Accent)),
            },
            Property {
                id: PropertyId::Resources,
                value: PropertyValue::ResourceOverrides(resources),
            },
            Property {
                id: PropertyId::Style,
                value: PropertyValue::ButtonStyle(ButtonStyle::Subtle),
            },
            Property {
                id: PropertyId::KeyboardAccelerators,
                value: PropertyValue::KeyAccelerators(accelerators),
            },
        ]
    );

    let mutations = runtime
        .update(Button::new().background(Color::rgb(20, 30, 40)))
        .unwrap();
    let Mutation::SetProperties { set, clear, .. } = &mutations[0] else {
        panic!("expected property mutation");
    };
    assert_eq!(
        set.as_ref(),
        [Property {
            id: PropertyId::Background,
            value: PropertyValue::Brush(Brush::Solid(Color::rgb(20, 30, 40))),
        }]
    );
    assert_eq!(
        clear.as_ref(),
        [
            PropertyId::Resources,
            PropertyId::Style,
            PropertyId::KeyboardAccelerators,
        ]
    );
    assert!(
        runtime
            .update(Button::new())
            .unwrap()
            .iter()
            .any(|mutation| {
                matches!(
                    mutation,
                    Mutation::SetProperties { clear, .. }
                        if clear.as_ref() == [PropertyId::Background]
                )
            })
    );
}

#[test]
fn a_double_resource_override_is_recorded_and_diffed_like_the_others() {
    let wide = ResourceOverrides::new().set("ExampleDoubleResource", 720.0);
    assert_eq!(
        wide.values().collect::<Vec<_>>(),
        [("ExampleDoubleResource", &ResourceValue::Double(720.0))]
    );
    assert_eq!(ResourceValue::from(720.0), ResourceValue::Double(720.0));
    assert_eq!(
        wide,
        ResourceOverrides::new().set("ExampleDoubleResource", ResourceValue::Double(720.0))
    );
    assert_ne!(
        wide,
        ResourceOverrides::new().set("ExampleDoubleResource", 640.0)
    );

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(Button::new().resource_overrides(wide.clone()))
        .unwrap();
    let button = runtime.graph().root().unwrap();
    assert_eq!(
        runtime.graph().properties(button).unwrap(),
        [Property {
            id: PropertyId::Resources,
            value: PropertyValue::ResourceOverrides(wide.clone()),
        }]
    );
    assert!(
        runtime
            .update(Button::new().resource_overrides(wide))
            .unwrap()
            .is_empty()
    );

    let narrow = ResourceOverrides::new().set("ExampleDoubleResource", 640.0);
    let mutations = runtime
        .update(Button::new().resource_overrides(narrow.clone()))
        .unwrap();
    let Mutation::SetProperties { set, clear, .. } = &mutations[0] else {
        panic!("expected property mutation");
    };
    assert_eq!(
        set.as_ref(),
        [Property {
            id: PropertyId::Resources,
            value: PropertyValue::ResourceOverrides(narrow),
        }]
    );
    assert!(clear.is_empty());

    let mutations = runtime.update(Button::new()).unwrap();
    let Mutation::SetProperties { set, clear, .. } = &mutations[0] else {
        panic!("expected property mutation");
    };
    assert!(set.is_empty());
    assert_eq!(clear.as_ref(), [PropertyId::Resources]);
}

#[test]
fn a_double_resource_override_must_be_finite_and_non_negative() {
    let _ = ResourceOverrides::new().set("Zero", 0.0);
    for value in [f64::NAN, -1.0, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(
            std::panic::catch_unwind(|| ResourceOverrides::new().set("Bad", value)).is_err(),
            "{value} was accepted"
        );
    }
}

#[test]
fn icon_slots_record_set_update_clear_and_unchanged_updates() {
    let initial_icon = Icon::font("\u{E721}");
    let initial = NavigationViewItem::new()
        .content("Search")
        .icon(initial_icon.clone());
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime.update(initial.clone()).unwrap();
    let item = runtime.graph().root().unwrap();

    assert!(runtime.update(initial).unwrap().is_empty());
    assert_eq!(
        runtime.graph().properties(item).unwrap(),
        [Property {
            id: PropertyId::Icon,
            value: PropertyValue::Icon(initial_icon),
        }]
    );

    let path = Icon::path("M 0,0 L 8,8");
    let mutations = runtime
        .update(
            NavigationViewItem::new()
                .content("Search")
                .icon(path.clone()),
        )
        .unwrap();
    let Mutation::SetProperties { set, clear, .. } = &mutations[0] else {
        panic!("expected property mutation");
    };
    assert_eq!(
        set.as_ref(),
        [Property {
            id: PropertyId::Icon,
            value: PropertyValue::Icon(path),
        }]
    );
    assert!(clear.is_empty());

    let mutations = runtime
        .update(NavigationViewItem::new().content("Search"))
        .unwrap();
    assert!(mutations.iter().any(|mutation| {
        matches!(
            mutation,
            Mutation::SetProperties { clear, .. } if clear.as_ref() == [PropertyId::Icon]
        )
    }));
}

#[test]
fn text_box_text_builder_sets_replaces_and_clears() {
    assert_eq!(TextBox::new(), TextBox::default());
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime.update(TextBox::new()).unwrap();
    let object = runtime.graph().root().unwrap();
    assert!(runtime.graph().properties(object).unwrap().is_empty());

    let text_box = TextBox::new().text("First").text("Last");
    let mutations = runtime.update(text_box.clone()).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object: target, set, clear }]
            if *target == object && clear.is_empty() && set.as_ref() == [
                Property {
                    id: PropertyId::Text,
                    value: PropertyValue::String(Rc::from("Last")),
                },
            ]
    ));
    assert!(runtime.update(text_box).unwrap().is_empty());

    let mutations = runtime.update(TextBox::new()).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object: target, set, clear }]
            if *target == object && set.is_empty() && clear.as_ref() == [PropertyId::Text]
    ));
    assert!(runtime.update(TextBox::default()).unwrap().is_empty());
}

#[test]
fn text_box_appearance_records_set_and_clear() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            TextBox::new()
                .text("Text")
                .placeholder_text("Enter text")
                .accepts_return(true)
                .text_wrapping(TextWrapping::Wrap),
        )
        .unwrap();
    let text_box = runtime.graph().root().unwrap();

    assert_eq!(
        runtime.graph().properties(text_box).unwrap(),
        [
            Property {
                id: PropertyId::Text,
                value: PropertyValue::String(Rc::from("Text")),
            },
            Property {
                id: PropertyId::PlaceholderText,
                value: PropertyValue::String(Rc::from("Enter text")),
            },
            Property {
                id: PropertyId::AcceptsReturn,
                value: PropertyValue::Bool(true),
            },
            Property {
                id: PropertyId::TextWrapping,
                value: PropertyValue::Enum {
                    kind: "TextWrapping",
                    variant: "Wrap",
                },
            },
        ]
    );

    let mutations = runtime.update(TextBox::new().text("Text")).unwrap();
    let Mutation::SetProperties { set, clear, .. } = &mutations[0] else {
        panic!("expected property mutation");
    };
    assert!(set.is_empty());
    assert_eq!(
        clear.as_ref(),
        [
            PropertyId::PlaceholderText,
            PropertyId::AcceptsReturn,
            PropertyId::TextWrapping,
        ]
    );
}

#[test]
fn text_box_read_only_and_alignment_update_and_clear() {
    let view = || {
        TextBox::new()
            .text("Text")
            .is_read_only(true)
            .text_alignment(TextAlignment::Center)
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime.update(view()).unwrap();
    let object = runtime.graph().root().unwrap();
    assert!(runtime.update(view()).unwrap().is_empty());

    let mutations = runtime
        .update(
            TextBox::new()
                .text("Text")
                .is_read_only(false)
                .text_alignment(TextAlignment::Right),
        )
        .unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object: target, set, clear }]
            if *target == object && clear.is_empty() && set.as_ref() == [
                Property {
                    id: PropertyId::IsReadOnly,
                    value: PropertyValue::Bool(false),
                },
                Property {
                    id: PropertyId::TextAlignment,
                    value: TextAlignment::Right.property_value(),
                },
            ]
    ));
    let mutations = runtime.update(TextBox::new().text("Text")).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object: target, set, clear }]
            if *target == object && set.is_empty()
                && clear.as_ref() == [PropertyId::IsReadOnly, PropertyId::TextAlignment]
    ));
    assert!(
        runtime
            .update(TextBox::new().text("Text"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn shared_value_validation_rejects_invalid_inputs() {
    for (x, y) in [
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
        (f64::MAX, 0.0),
        (0.0, -f64::MAX),
    ] {
        assert!(std::panic::catch_unwind(|| Border::new().translation(x, y)).is_err());
        assert!(
            validate_property(
                ObjectType::Border,
                &Property {
                    id: PropertyId::Translation,
                    value: PropertyValue::Vector2([x, y]),
                }
            )
            .is_err()
        );
    }
    assert!(HyperlinkButton::new().navigate_uri("not a uri").is_err());
    assert!(BitmapIcon::new().uri_source("").is_err());
    assert!(
        std::panic::catch_unwind(|| {
            ResourceOverrides::new().set("", Color::rgb(0, 0, 0));
        })
        .is_err()
    );
    assert!(
        std::panic::catch_unwind(|| {
            ResourceOverrides::new().set("Bad", Thickness::uniform(f64::NAN));
        })
        .is_err()
    );
}

#[test]
fn translation_updates_both_axes_and_clears_independently() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    let view = || {
        Border::new()
            .translation(-120.0, 40.0)
            .translation_transition(Duration::from_secs(1))
    };
    runtime.update(view()).unwrap();
    assert!(runtime.update(view()).unwrap().is_empty());
    assert!(
        runtime
            .update(
                Border::new()
                    .translation_transition(Duration::from_secs(1))
                    .translation(-120.0, 40.0),
            )
            .unwrap()
            .is_empty()
    );
    let mutations = runtime
        .update(
            Border::new()
                .translation(80.0, -20.0)
                .translation_transition(Duration::from_secs(1)),
        )
        .unwrap();
    assert!(
        matches!(mutations.as_slice(), [Mutation::SetProperties { set, clear, .. }]
        if clear.is_empty() && set.as_ref() == [Property {
            id: PropertyId::Translation,
            value: PropertyValue::Vector2([80.0, -20.0]),
        }])
    );
    let mutations = runtime
        .update(Border::new().translation_transition(Duration::from_secs(1)))
        .unwrap();
    assert!(
        matches!(mutations.as_slice(), [Mutation::SetProperties { set, clear, .. }]
        if set.is_empty() && clear.as_ref() == [PropertyId::Translation])
    );
    let mutations = runtime.update(Border::new()).unwrap();
    assert!(
        matches!(mutations.as_slice(), [Mutation::SetProperties { set, clear, .. }]
        if set.is_empty() && clear.as_ref() == [PropertyId::TranslationTransition])
    );
}

#[test]
fn grid_placement_builders_enforce_native_boundaries() {
    assert!(std::panic::catch_unwind(|| Button::new().grid_row(-1)).is_err());
    assert!(std::panic::catch_unwind(|| Button::new().grid_column(-1)).is_err());
    assert!(std::panic::catch_unwind(|| Button::new().grid_row_span(-1)).is_err());
    assert!(std::panic::catch_unwind(|| Button::new().grid_row_span(0)).is_err());
    assert!(std::panic::catch_unwind(|| Button::new().grid_column_span(-1)).is_err());
    assert!(std::panic::catch_unwind(|| Button::new().grid_column_span(0)).is_err());

    Button::new()
        .grid_row(0)
        .grid_row(1)
        .grid_column(0)
        .grid_column(1)
        .grid_row_span(1)
        .grid_column_span(1);
}

#[test]
fn grid_length_builders_enforce_native_boundaries() {
    for value in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(std::panic::catch_unwind(|| GridLength::Pixel(value)).is_err());
        assert!(std::panic::catch_unwind(|| GridLength::Star(value)).is_err());
        assert!(std::panic::catch_unwind(|| GridLength::Auto.min(value)).is_err());
        assert!(std::panic::catch_unwind(|| GridLength::Auto.max(value)).is_err());
    }
    assert!(std::panic::catch_unwind(|| GridLength::Auto.max(1.0).min(2.0)).is_err());
    assert!(std::panic::catch_unwind(|| GridLength::Auto.min(2.0).max(1.0)).is_err());

    Grid::new().rows([
        GridLength::Auto,
        GridLength::STAR,
        GridLength::Pixel(0.0).min(0.0).max(1.0),
        GridLength::Star(2.0),
    ]);
}

#[test]
fn grid_definitions_update_and_clear_as_value_properties() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    let initial = Grid::new()
        .rows([GridLength::Auto, GridLength::Star(2.0)])
        .columns([GridLength::Pixel(20.0).min(10.0)]);
    let mutations = runtime.update(initial.clone()).unwrap();
    assert_eq!(
        mutations
            .iter()
            .filter_map(|mutation| match mutation {
                Mutation::SetProperties { set, .. } => Some(set.len()),
                _ => None,
            })
            .sum::<usize>(),
        2
    );
    assert!(runtime.update(initial).unwrap().is_empty());

    let mutations = runtime
        .update(Grid::new().rows([GridLength::Pixel(10.0)]))
        .unwrap();
    assert_eq!(
        mutations
            .iter()
            .filter_map(|mutation| match mutation {
                Mutation::SetProperties { set, clear, .. } => Some(
                    set.iter()
                        .filter(|property| {
                            matches!(property.id, PropertyId::GridRows | PropertyId::GridColumns)
                        })
                        .count()
                        + clear
                            .iter()
                            .filter(|property| {
                                matches!(property, PropertyId::GridRows | PropertyId::GridColumns)
                            })
                            .count(),
                ),
                _ => None,
            })
            .sum::<usize>(),
        2
    );
}

#[test]
fn shared_visual_properties_apply_to_handwritten_objects() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            TextBox::new()
                .text("Text")
                .width(240.0)
                .margin(Thickness::uniform(12.0)),
        )
        .unwrap();
    let text_box = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(text_box)
            .unwrap()
            .contains(&Property {
                id: PropertyId::Width,
                value: PropertyValue::F64(240.0),
            })
    );

    assert_eq!(
        runtime.update(TextBox::new().text("Text")).unwrap(),
        [Mutation::SetProperties {
            object: text_box,
            set: Rc::from([]),
            clear: Rc::from([PropertyId::Width, PropertyId::Margin]),
        }]
    );
}

#[test]
fn shared_capabilities_record_exact_property_and_focus_changes() {
    let reference: ElementRef = ElementRef::default();
    let mut adapter = RecordingAdapter::default();
    adapter.record_batches(true);
    let mut runtime = Runtime::new(adapter);
    runtime
        .update(
            StackPanel::new().children([
                Button::new()
                    .element_ref(&reference)
                    .is_enabled(false)
                    .grid_row(2)
                    .relative_align_left()
                    .automation_name("action")
                    .into(),
                TextBlock::new()
                    .text("Text")
                    .min_width(20.0)
                    .max_height(80.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .into(),
            ]),
        )
        .unwrap();
    let root = runtime.graph().root().unwrap();
    let children = runtime
        .graph()
        .children(root, RelationId::Children)
        .unwrap()
        .to_vec();
    assert_eq!(reference.get(), Some(children[0]));
    assert_eq!(runtime.adapter().batches().last().unwrap().len(), 7);
    assert_eq!(
        runtime
            .adapter()
            .batches()
            .last()
            .unwrap()
            .iter()
            .filter_map(|mutation| match mutation {
                Mutation::SetProperties { set, .. } => Some(set.len()),
                _ => None,
            })
            .sum::<usize>(),
        8
    );
    assert!(runtime.focus(&reference).unwrap());
    assert_eq!(runtime.adapter().focuses(), [children[0]]);

    let mutations = runtime
        .update(StackPanel::new().children([
            Button::new().element_ref(&reference).into(),
            TextBlock::new().text("Text").into(),
        ]))
        .unwrap();
    assert_eq!(mutations.len(), 2);
    assert_eq!(
        mutations
            .iter()
            .filter_map(|mutation| match mutation {
                Mutation::SetProperties { clear, .. } => Some(clear.len()),
                _ => None,
            })
            .sum::<usize>(),
        7
    );
    assert_eq!(reference.get(), Some(children[0]));
}

#[test]
fn button_content_and_click_use_generated_contracts() {
    let calls = Rc::new(Cell::new(0));
    let callback_calls = Rc::clone(&calls);
    let callback = Callback::new(move |()| callback_calls.set(callback_calls.get() + 1));
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            Button::new()
                .content(TextBlock::new().text("Deal"))
                .on_click(callback.clone()),
        )
        .unwrap();
    let button = runtime.graph().root().unwrap();
    let content = runtime.graph().child(button, RelationId::Content).unwrap();
    assert_eq!(runtime.graph().kind(button), Some(ObjectType::Button));
    assert_eq!(runtime.graph().kind(content), Some(ObjectType::TextBlock));

    runtime.adapter_mut().queue_event(EventDispatch::new(
        button,
        EventId::Click,
        EventValue::Unit(callback),
        EventPayload::Unit,
    ));
    assert_eq!(runtime.dispatch_native_events().unwrap(), 1);
    assert_eq!(calls.get(), 1);
}

#[test]
fn svg_sources_preserve_format_and_byte_value_identity() {
    let bytes = EncodedImage::from_static(b"<svg/>");
    let svg = ImageSource::svg(bytes.clone());
    assert_ne!(svg, ImageSource::encoded(bytes.clone()));
    assert_eq!(svg, ImageSource::svg(EncodedImage::new(b"<svg/>".to_vec())));
    assert_eq!(Icon::image_svg(bytes.clone()), Icon::image(svg.clone()));
    let views: [View; 2] = [
        Image::new().source_svg(bytes.clone()).into(),
        ImageIcon::new().source_svg(bytes).into(),
    ];
    for view in views {
        let mut runtime = Runtime::new(RecordingAdapter::default());
        runtime.update(view).unwrap();
        assert_eq!(
            runtime
                .graph()
                .properties(runtime.graph().root().unwrap())
                .unwrap()[0]
                .value,
            PropertyValue::ImageSource(svg.clone())
        );
    }
}

#[test]
fn final_value_parity_contracts_are_typed() {
    let mut image = Runtime::new(RecordingAdapter::default());
    image
        .update(
            Image::new()
                .source("https://example.com/image.png")
                .unwrap(),
        )
        .unwrap();
    assert!(matches!(
        &image.graph().properties(image.graph().root().unwrap()).unwrap()[0].value,
        PropertyValue::ImageSource(value)
            if matches!(
                value.value(),
                ImageSourceValue::Uri(value)
                    if value.as_ref() == "https://example.com/image.png"
            )
    ));
    image
        .update(Image::new().source_file(r"C:\work dir\a#b%20.png").unwrap())
        .unwrap();
    assert!(matches!(
        &image.graph().properties(image.graph().root().unwrap()).unwrap()[0].value,
        PropertyValue::ImageSource(value)
            if matches!(
                value.value(),
                ImageSourceValue::Uri(value)
                    if value.as_ref() == "file:///C:/work%20dir/a%23b%2520.png"
            )
    ));
    let encoded = EncodedImage::new(Vec::from(b"encoded image"));
    image
        .update(Image::new().source_data(encoded.clone()))
        .unwrap();
    assert!(matches!(
        &image.graph().properties(image.graph().root().unwrap()).unwrap()[0].value,
        PropertyValue::ImageSource(value)
            if matches!(value.value(), ImageSourceValue::Encoded(value) if value == &encoded)
    ));
    assert!(Image::new().source_file(r"images\asset.png").is_err());
    assert_eq!(
        EncodedImage::from_static(b"encoded image"),
        EncodedImage::new(Vec::from(b"encoded image"))
    );

    let rich_text = RichText::new([
        RichTextParagraph::new([
            RichTextInline::Run(RichTextRun::plain("First")),
            RichTextInline::Run(RichTextRun::plain("!").font_family("Segoe UI Emoji")),
            RichTextInline::LineBreak,
        ]),
        RichTextParagraph::new([RichTextInline::Hyperlink(RichTextHyperlink {
            text: "Second".into(),
            uri: "https://example.com".into(),
        })]),
    ]);
    assert_eq!(RichTextRun::plain("First").font_family, None);
    assert_ne!(
        RichTextRun::plain("!"),
        RichTextRun::plain("!").font_family("Segoe UI Emoji"),
        "a changed font is a changed text"
    );
    let mut rich = Runtime::new(RecordingAdapter::default());
    rich.update(RichTextBlock::new().paragraphs(rich_text.clone()))
        .unwrap();
    assert_eq!(
        rich.graph()
            .properties(rich.graph().root().unwrap())
            .unwrap()[0]
            .value,
        PropertyValue::RichText(rich_text)
    );

    let color = Color::rgb(10, 20, 30);
    let color_values = Rc::new(RefCell::new(Vec::new()));
    let color_callback = {
        let values = Rc::clone(&color_values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let mut picker = Runtime::new(RecordingAdapter::default());
    picker
        .update(
            ColorPicker::new()
                .color(color)
                .on_color_changed(color_callback.clone()),
        )
        .unwrap();
    let object = picker.graph().root().unwrap();
    picker.adapter_mut().queue_event(EventDispatch::new(
        object,
        EventId::ColorChanged,
        EventValue::Color(color_callback),
        EventPayload::Color(color),
    ));
    assert_eq!(picker.dispatch_native_events().unwrap(), 1);
    assert_eq!(&*color_values.borrow(), &[color]);

    let date = DateTime::from_unix_secs(1_700_000_000);
    let date_values = Rc::new(RefCell::new(Vec::new()));
    let date_callback = {
        let values = Rc::clone(&date_values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let mut date_picker = Runtime::new(RecordingAdapter::default());
    date_picker
        .update(DatePicker::new().on_date_changed(date_callback.clone()))
        .unwrap();
    let object = date_picker.graph().root().unwrap();
    date_picker.adapter_mut().queue_event(EventDispatch::new(
        object,
        EventId::SelectedDateChanged,
        EventValue::OptionalDateTime(date_callback),
        EventPayload::OptionalDateTime(Some(date)),
    ));
    assert_eq!(date_picker.dispatch_native_events().unwrap(), 1);
    assert_eq!(&*date_values.borrow(), &[Some(date)]);

    let time = TimeSpan::from_millis(90_000);
    let time_values = Rc::new(RefCell::new(Vec::new()));
    let time_callback = {
        let values = Rc::clone(&time_values);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let mut time_picker = Runtime::new(RecordingAdapter::default());
    time_picker
        .update(TimePicker::new().on_time_changed(time_callback.clone()))
        .unwrap();
    let object = time_picker.graph().root().unwrap();
    time_picker.adapter_mut().queue_event(EventDispatch::new(
        object,
        EventId::SelectedTimeChanged,
        EventValue::OptionalTimeSpan(time_callback),
        EventPayload::OptionalTimeSpan(Some(time)),
    ));
    assert_eq!(time_picker.dispatch_native_events().unwrap(), 1);
    assert_eq!(&*time_values.borrow(), &[Some(time)]);

    let modes = Rc::new(RefCell::new(Vec::new()));
    let mode_callback = {
        let values = Rc::clone(&modes);
        Callback::new(move |value| values.borrow_mut().push(value))
    };
    let mut navigation = Runtime::new(RecordingAdapter::default());
    navigation
        .update(NavigationView::new().on_display_mode_changed(mode_callback.clone()))
        .unwrap();
    let object = navigation.graph().root().unwrap();
    navigation.adapter_mut().queue_event(EventDispatch::new(
        object,
        EventId::DisplayModeChanged,
        EventValue::NavigationViewDisplayMode(mode_callback),
        EventPayload::NavigationViewDisplayMode(NavigationViewDisplayMode::Compact),
    ));
    assert_eq!(navigation.dispatch_native_events().unwrap(), 1);
    assert_eq!(&*modes.borrow(), &[NavigationViewDisplayMode::Compact]);
}

#[test]
fn teaching_tip_records_action_button_style_and_dispatches_close_reason() {
    let reasons = Rc::new(RefCell::new(Vec::new()));
    let reason_callback = {
        let reasons = Rc::clone(&reasons);
        Callback::new(move |reason| reasons.borrow_mut().push(reason))
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            TeachingTip::new()
                .action_button_style(ButtonStyle::Accent)
                .on_closed(reason_callback.clone()),
        )
        .unwrap();
    let object = runtime.graph().root().unwrap();
    assert_eq!(
        runtime.graph().properties(object).unwrap(),
        [Property {
            id: PropertyId::ActionButtonStyle,
            value: PropertyValue::ButtonStyle(ButtonStyle::Accent),
        }]
    );
    for reason in [
        TeachingTipCloseReason::CloseButton,
        TeachingTipCloseReason::LightDismiss,
        TeachingTipCloseReason::Programmatic,
    ] {
        runtime.adapter_mut().queue_event(EventDispatch::new(
            object,
            EventId::Closed,
            EventValue::TeachingTipCloseReason(reason_callback.clone()),
            EventPayload::TeachingTipCloseReason(reason),
        ));
    }
    assert_eq!(runtime.dispatch_native_events().unwrap(), 3);
    assert_eq!(
        &*reasons.borrow(),
        &[
            TeachingTipCloseReason::CloseButton,
            TeachingTipCloseReason::LightDismiss,
            TeachingTipCloseReason::Programmatic,
        ]
    );

    let mutations = runtime.update(TeachingTip::new()).unwrap();
    let Mutation::SetProperties { clear, .. } = &mutations[0] else {
        panic!("expected property clear mutation");
    };
    assert_eq!(clear.as_ref(), [PropertyId::ActionButtonStyle]);
}

#[test]
fn generated_controls_cover_distinct_native_value_and_relation_shapes() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            StackPanel::new()
                .spacing(8.0)
                .orientation(Orientation::Horizontal)
                .children([
                    Slider::new().minimum(-10.0).maximum(10.0).value(2.5).into(),
                    CheckBox::new()
                        .is_checked(Some(true))
                        .content(TextBlock::new().text("Enabled"))
                        .into(),
                    ScrollViewer::new()
                        .content(
                            Canvas::new().children([TextBlock::new()
                                .text("Scrollable canvas")
                                .canvas_left(12.0)
                                .canvas_top(24.0)
                                .into()]),
                        )
                        .into(),
                ]),
        )
        .unwrap();

    let root = runtime.graph().root().unwrap();
    assert_eq!(
        runtime.graph().properties(root).unwrap(),
        [
            Property {
                id: PropertyId::Spacing,
                value: PropertyValue::F64(8.0),
            },
            Property {
                id: PropertyId::Orientation,
                value: PropertyValue::Enum {
                    kind: "Orientation",
                    variant: "Horizontal",
                },
            },
        ]
    );
    let children = runtime
        .graph()
        .children(root, RelationId::Children)
        .unwrap();
    assert_eq!(runtime.graph().kind(children[0]), Some(ObjectType::Slider));
    assert_eq!(
        runtime.graph().properties(children[0]).unwrap(),
        [
            Property {
                id: PropertyId::Minimum,
                value: PropertyValue::F64(-10.0),
            },
            Property {
                id: PropertyId::Maximum,
                value: PropertyValue::F64(10.0),
            },
            Property {
                id: PropertyId::Value,
                value: PropertyValue::F64(2.5),
            },
        ]
    );
    assert_eq!(
        runtime.graph().kind(children[1]),
        Some(ObjectType::CheckBox)
    );
    assert_eq!(
        runtime.graph().properties(children[1]).unwrap(),
        [Property {
            id: PropertyId::IsChecked,
            value: PropertyValue::OptionalBool(Some(true)),
        }]
    );
    let check_box_content = runtime
        .graph()
        .child(children[1], RelationId::Content)
        .unwrap();
    assert_eq!(
        runtime.graph().kind(check_box_content),
        Some(ObjectType::TextBlock)
    );
    assert_eq!(
        runtime.graph().kind(children[2]),
        Some(ObjectType::ScrollViewer)
    );
    let canvas = runtime
        .graph()
        .child(children[2], RelationId::Content)
        .unwrap();
    assert_eq!(runtime.graph().kind(canvas), Some(ObjectType::Canvas));
    assert_eq!(
        runtime
            .graph()
            .children(canvas, RelationId::Children)
            .unwrap()
            .len(),
        1
    );
    let canvas_child = runtime
        .graph()
        .children(canvas, RelationId::Children)
        .unwrap()[0];
    assert_eq!(
        runtime.graph().properties(canvas_child).unwrap(),
        [
            Property {
                id: PropertyId::CanvasLeft,
                value: PropertyValue::F64(12.0),
            },
            Property {
                id: PropertyId::CanvasTop,
                value: PropertyValue::F64(24.0),
            },
            Property {
                id: PropertyId::Text,
                value: PropertyValue::String(Rc::from("Scrollable canvas")),
            },
        ]
    );

    let mutations = runtime
        .update(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children([
                    Slider::new().value(2.5).maximum(10.0).minimum(-10.0).into(),
                    CheckBox::new()
                        .content(TextBlock::new().text("Enabled"))
                        .is_checked(Some(true))
                        .into(),
                    ScrollViewer::new()
                        .content(
                            Canvas::new().children([TextBlock::new()
                                .text("Scrollable canvas")
                                .canvas_top(24.0)
                                .canvas_left(12.0)
                                .into()]),
                        )
                        .into(),
                ]),
        )
        .unwrap();
    assert!(mutations.is_empty());

    let mutations = runtime
        .update(
            StackPanel::new().children([
                Slider::new().into(),
                CheckBox::new()
                    .content(TextBlock::new().text("Enabled"))
                    .into(),
                ScrollViewer::new()
                    .content(
                        Canvas::new().children([TextBlock::new().text("Scrollable canvas").into()]),
                    )
                    .into(),
            ]),
        )
        .unwrap();
    assert!(mutations.iter().any(|mutation| {
        matches!(
            mutation,
            Mutation::SetProperties { object, clear, .. }
                if *object == root
                    && clear.len() == 2
                    && clear.contains(&PropertyId::Spacing)
                    && clear.contains(&PropertyId::Orientation)
        )
    }));
    let children = runtime
        .graph()
        .children(root, RelationId::Children)
        .unwrap();
    assert!(runtime.graph().properties(root).unwrap().is_empty());
    assert!(runtime.graph().properties(children[0]).unwrap().is_empty());
    assert!(runtime.graph().properties(children[1]).unwrap().is_empty());
    let canvas = runtime
        .graph()
        .child(children[2], RelationId::Content)
        .unwrap();
    let canvas_child = runtime
        .graph()
        .children(canvas, RelationId::Children)
        .unwrap()[0];
    assert_eq!(
        runtime.graph().properties(canvas_child).unwrap(),
        [Property {
            id: PropertyId::Text,
            value: PropertyValue::String(Rc::from("Scrollable canvas")),
        }]
    );
}

#[test]
fn a_button_records_its_padding_and_corner_radius() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            Button::new()
                .padding(Thickness::new(11.0, 0.0, 3.0, 0.0))
                .corner_radius(CornerRadius::new(4.0, 0.0, 0.0, 4.0)),
        )
        .unwrap();
    let button = runtime.graph().root().unwrap();
    let properties = runtime.graph().properties(button).unwrap();
    assert!(properties.contains(&Property {
        id: PropertyId::Padding,
        value: PropertyValue::Thickness(Thickness::new(11.0, 0.0, 3.0, 0.0)),
    }));
    assert!(properties.contains(&Property {
        id: PropertyId::CornerRadius,
        value: PropertyValue::CornerRadius(CornerRadius::new(4.0, 0.0, 0.0, 4.0)),
    }));
}

#[test]
#[should_panic(expected = "Button.Padding requires finite_non_negative")]
fn a_button_rejects_a_negative_padding() {
    let _ = Button::new().padding(Thickness::new(-1.0, 0.0, 0.0, 0.0));
}

#[test]
fn toggle_button_records_padding_and_corner_radius() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            ToggleButton::new()
                .padding(Thickness::new(10.0, 3.0, 10.0, 3.0))
                .corner_radius(CornerRadius::uniform(12.0)),
        )
        .unwrap();
    let toggle = runtime.graph().root().unwrap();
    let properties = runtime.graph().properties(toggle).unwrap();
    assert!(properties.contains(&Property {
        id: PropertyId::Padding,
        value: PropertyValue::Thickness(Thickness::new(10.0, 3.0, 10.0, 3.0)),
    }));
    assert!(properties.contains(&Property {
        id: PropertyId::CornerRadius,
        value: PropertyValue::CornerRadius(CornerRadius::uniform(12.0)),
    }));
}

#[test]
#[should_panic(expected = "ToggleButton.Padding requires finite_non_negative")]
fn toggle_button_rejects_a_negative_padding() {
    let _ = ToggleButton::new().padding(Thickness::new(-1.0, 0.0, 0.0, 0.0));
}

#[test]
fn search_controls_record_corner_radius() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(ComboBox::new().corner_radius(CornerRadius::new(4.0, 0.0, 0.0, 4.0)))
        .unwrap();
    let combo = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(combo)
            .unwrap()
            .contains(&Property {
                id: PropertyId::CornerRadius,
                value: PropertyValue::CornerRadius(CornerRadius::new(4.0, 0.0, 0.0, 4.0)),
            })
    );

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(AutoSuggestBox::new().corner_radius(CornerRadius::new(0.0, 4.0, 4.0, 0.0)))
        .unwrap();
    let box_node = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(box_node)
            .unwrap()
            .contains(&Property {
                id: PropertyId::CornerRadius,
                value: PropertyValue::CornerRadius(CornerRadius::new(0.0, 4.0, 4.0, 0.0)),
            })
    );
}

#[test]
fn icon_foregrounds_record_the_same_theme_brush_as_text() {
    let expected = Property {
        id: PropertyId::Foreground,
        value: PropertyValue::Brush(Brush::Theme(ThemeBrush::PrimaryText)),
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());

    runtime
        .update(TextBlock::new().foreground(ThemeBrush::PrimaryText))
        .unwrap();
    let text = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(text)
            .unwrap()
            .contains(&expected)
    );

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            SymbolIcon::new()
                .symbol(Symbol::Previous)
                .foreground(ThemeBrush::PrimaryText),
        )
        .unwrap();
    let symbol = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(symbol)
            .unwrap()
            .contains(&expected)
    );

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            FontIcon::new()
                .glyph("\u{E700}")
                .foreground(ThemeBrush::PrimaryText),
        )
        .unwrap();
    let font = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(font)
            .unwrap()
            .contains(&expected)
    );

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            PathIcon::new()
                .data("M 0,0 L 8,8")
                .foreground(ThemeBrush::PrimaryText),
        )
        .unwrap();
    let path = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(path)
            .unwrap()
            .contains(&expected)
    );

    // Undeclared again, the path goes back to the inherited foreground.
    runtime.update(PathIcon::new().data("M 0,0 L 8,8")).unwrap();
    let path = runtime.graph().root().unwrap();
    assert!(
        !runtime
            .graph()
            .properties(path)
            .unwrap()
            .iter()
            .any(|property| property.id == PropertyId::Foreground)
    );
}

#[test]
fn a_text_block_records_its_own_font_family_and_drops_it_when_undeclared() {
    let family = Property {
        id: PropertyId::FontFamily,
        value: PropertyValue::String(Rc::from("Cascadia Mono, Consolas")),
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            TextBlock::new()
                .text("482 913")
                .font_family("Cascadia Mono, Consolas"),
        )
        .unwrap();
    let text = runtime.graph().root().unwrap();
    assert!(runtime.graph().properties(text).unwrap().contains(&family));

    // Undeclared again, the text goes back to the implicit style's font
    // (`register_text_block_font`) or WinUI's.
    runtime.update(TextBlock::new().text("482 913")).unwrap();
    let text = runtime.graph().root().unwrap();
    assert!(
        !runtime
            .graph()
            .properties(text)
            .unwrap()
            .iter()
            .any(|property| property.id == PropertyId::FontFamily)
    );
}

#[test]
fn a_text_blocks_highlighters_are_replaced_when_they_change_and_cleared_when_undeclared() {
    let yellow = Color::rgb(0xFF, 0xF1, 0x00);
    let black = Color::rgb(0, 0, 0);
    let first = TextHighlighter::new([TextRange::new(0, 4)])
        .background(yellow)
        .foreground(black);
    let second = TextHighlighter::new([TextRange::new(0, 4), TextRange::new(9, 3)])
        .background(yellow)
        .foreground(black);
    let view = |highlighters: Vec<TextHighlighter>| {
        TextBlock::new()
            .text("Okojo or Rus")
            .text_highlighters(highlighters)
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime.update(view(vec![first.clone()])).unwrap();
    let root = runtime.graph().root().unwrap();
    assert!(runtime.update(view(vec![first])).unwrap().is_empty());

    // New ranges replace the highlighters as a whole.
    let mutations = runtime.update(view(vec![second.clone()])).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object, set, clear }]
            if *object == root && clear.is_empty()
                && set.as_ref() == [Property {
                    id: PropertyId::TextHighlighters,
                    value: PropertyValue::TextHighlighters(Rc::from([second.clone()])),
                }]
    ));

    // None declared, or the property left out, clears them.
    let mutations = runtime.update(view(Vec::new())).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { set, .. }]
            if set.as_ref() == [Property {
                id: PropertyId::TextHighlighters,
                value: PropertyValue::TextHighlighters(Rc::from([])),
            }]
    ));
    runtime.update(view(vec![second])).unwrap();
    let mutations = runtime
        .update(TextBlock::new().text("Okojo or Rus"))
        .unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object, set, clear }]
            if *object == root && set.is_empty()
                && clear.as_ref() == [PropertyId::TextHighlighters]
    ));
}

#[test]
fn the_suggestion_list_opens_and_closes_as_declared() {
    let open = Property {
        id: PropertyId::IsSuggestionListOpen,
        value: PropertyValue::Bool(true),
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime.update(AutoSuggestBox::new()).unwrap();
    let root = runtime.graph().root().unwrap();
    let mutations = runtime
        .update(
            AutoSuggestBox::new()
                .items_source(["recent"])
                .is_suggestion_list_open(true),
        )
        .unwrap();
    // After the items, so the list opens over them.
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { object, set, clear }]
            if *object == root && clear.is_empty()
                && set.len() == 2
                && set[0].id == PropertyId::ItemsSource
                && set[1] == open
    ));
    let mutations = runtime.update(AutoSuggestBox::new()).unwrap();
    assert!(matches!(
        mutations.as_slice(),
        [Mutation::SetProperties { clear, .. }]
            if clear.contains(&PropertyId::IsSuggestionListOpen)
    ));
}

#[test]
fn theme_brush_resource_keys_must_be_xaml_names() {
    assert_eq!(
        Brush::from(ThemeBrush::Resource("App.Folder_Brush1")),
        Brush::Theme(ThemeBrush::Resource("App.Folder_Brush1"))
    );
    for key in ["", "Bad Key", "Bad'Key", "Bad}Key", "Bad<Key", "Bad\"Key"] {
        assert!(std::panic::catch_unwind(|| Brush::from(ThemeBrush::Resource(key))).is_err());
        assert!(std::panic::catch_unwind(|| ThemeBrush::Resource(key).resource_key()).is_err());
    }
}

#[test]
fn resource_theme_brushes_use_their_key_verbatim() {
    assert_eq!(
        ThemeBrush::Resource("TextFillColorSecondaryBrush").resource_key(),
        "TextFillColorSecondaryBrush"
    );
    assert_eq!(
        ThemeBrush::Accent.resource_key(),
        "AccentFillColorDefaultBrush"
    );

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(TextBlock::new().foreground(ThemeBrush::Resource("TextFillColorSecondaryBrush")))
        .unwrap();
    let text = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(text)
            .unwrap()
            .contains(&Property {
                id: PropertyId::Foreground,
                value: PropertyValue::Brush(Brush::Theme(ThemeBrush::Resource(
                    "TextFillColorSecondaryBrush"
                ))),
            })
    );
}

#[test]
fn theme_color_registration_replaces_by_key() {
    let first = ThemeColorResource {
        key: "RegistrationTestBrush",
        light: Color::rgb(1, 2, 3),
        dark: Color::rgb(4, 5, 6),
    };
    let second = ThemeColorResource {
        light: Color::rgb(7, 8, 9),
        ..first
    };
    register_theme_colors(&[first]);
    register_theme_colors(&[second]);
    let registered: Vec<_> = registered_theme_colors()
        .into_iter()
        .filter(|color| color.key == first.key)
        .collect();
    assert_eq!(registered, [second]);
    for key in ["", "Bad'Key", "Bad Key"] {
        assert!(
            std::panic::catch_unwind(|| register_theme_colors(&[ThemeColorResource {
                key,
                ..first
            }]))
            .is_err()
        );
    }
}

#[test]
fn resource_double_registration_replaces_by_key() {
    register_resource_doubles(&[("RegistrationTestDouble", 1.0)]);
    register_resource_doubles(&[("RegistrationTestDouble", 2.5)]);
    let registered: Vec<_> = registered_resource_doubles()
        .into_iter()
        .filter(|(key, _)| *key == "RegistrationTestDouble")
        .collect();
    assert_eq!(registered, [("RegistrationTestDouble", 2.5)]);
    assert!(std::panic::catch_unwind(|| register_resource_doubles(&[("", 1.0)])).is_err());
    assert!(std::panic::catch_unwind(|| register_resource_doubles(&[("Bad'Key", 1.0)])).is_err());
    assert!(std::panic::catch_unwind(|| register_resource_doubles(&[("Bad", f64::NAN)])).is_err());
}

#[test]
fn resource_font_registration_replaces_by_key() {
    register_resource_fonts(&[("RegistrationTestFont", "Segoe UI")]);
    register_resource_fonts(&[("RegistrationTestFont", "Segoe UI Variable Static Display")]);
    let registered: Vec<_> = registered_resource_fonts()
        .into_iter()
        .filter(|(key, _)| *key == "RegistrationTestFont")
        .collect();
    assert_eq!(
        registered,
        [("RegistrationTestFont", "Segoe UI Variable Static Display")]
    );
    assert!(std::panic::catch_unwind(|| register_resource_fonts(&[("", "Segoe UI")])).is_err());
    assert!(std::panic::catch_unwind(|| register_resource_fonts(&[("Bad", "")])).is_err());
    assert!(std::panic::catch_unwind(|| register_resource_fonts(&[("Bad", "A<B")])).is_err());
}

#[test]
fn text_block_font_registration_keeps_the_last_family() {
    register_text_block_font("Segoe UI");
    register_text_block_font("Segoe UI Variable Static Display");
    assert_eq!(
        registered_text_block_font(),
        Some("Segoe UI Variable Static Display")
    );
    assert!(std::panic::catch_unwind(|| register_text_block_font("")).is_err());
    assert!(std::panic::catch_unwind(|| register_text_block_font("A<B")).is_err());
    assert!(std::panic::catch_unwind(|| register_text_block_font("A'B")).is_err());
    assert_eq!(
        registered_text_block_font(),
        Some("Segoe UI Variable Static Display")
    );
}

#[test]
fn menu_item_swatch_applies_only_to_items() {
    let brush = ThemeBrush::Resource("K");
    assert!(matches!(
        MenuItem::item("a", "A").swatch(brush),
        MenuItem::Item { swatch: Some(value), .. } if value == brush
    ));
    assert!(matches!(
        MenuItem::disabled("a", "A").swatch(brush),
        MenuItem::Item {
            swatch: Some(_),
            enabled: false,
            ..
        }
    ));
    assert!(matches!(
        MenuItem::item("a", "A"),
        MenuItem::Item { swatch: None, .. }
    ));
    assert_eq!(
        MenuItem::separator("s").swatch(brush),
        MenuItem::separator("s")
    );
    let submenu = MenuItem::submenu("m", "M", [MenuItem::item("a", "A")]);
    assert_eq!(submenu.clone().swatch(brush), submenu);
    assert!(
        std::panic::catch_unwind(|| MenuItem::item("a", "A").swatch(ThemeBrush::Resource("Bad'")))
            .is_err()
    );
}

#[test]
fn scoped_key_accelerators_differ_from_window_wide_ones() {
    let accelerator = KeyAccelerator::new(AcceleratorKey::Enter, AcceleratorModifiers::None, || {});
    let window = KeyAccelerators::new([accelerator.clone()]);
    let scoped = KeyAccelerators::scoped([accelerator]);

    assert!(!window.is_scoped());
    assert!(scoped.is_scoped());
    assert_ne!(window, scoped);
    assert_eq!(scoped.values().len(), 1);
    assert!(!KeyAccelerators::default().is_scoped());
}

#[test]
fn icon_foregrounds_are_part_of_the_icon_value() {
    let plain = Icon::font("\u{E8B7}");
    assert_eq!(plain.foreground_brush(), None);
    assert_eq!(plain, Icon::font("\u{E8B7}"));

    let themed = Icon::font("\u{E8B7}").foreground(ThemeBrush::Resource("FolderBrush"));
    assert_eq!(
        themed.foreground_brush(),
        Some(Brush::Theme(ThemeBrush::Resource("FolderBrush")))
    );
    assert_ne!(themed, plain);

    let solid = Icon::symbol(Symbol::Mail).foreground(Color::rgb(1, 2, 3));
    assert_eq!(
        solid.foreground_brush(),
        Some(Brush::Solid(Color::rgb(1, 2, 3)))
    );

    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(NavigationViewItem::new().content("Inbox").icon(plain))
        .unwrap();
    let item = runtime.graph().root().unwrap();
    let mutations = runtime
        .update(
            NavigationViewItem::new()
                .content("Inbox")
                .icon(themed.clone()),
        )
        .unwrap();
    assert!(mutations.iter().any(|mutation| {
        matches!(
            mutation,
            Mutation::SetProperties { set, .. } if set.as_ref() == [Property {
                id: PropertyId::Icon,
                value: PropertyValue::Icon(themed.clone()),
            }]
        )
    }));
    assert_eq!(
        runtime.graph().properties(item).unwrap(),
        [Property {
            id: PropertyId::Icon,
            value: PropertyValue::Icon(themed),
        }]
    );
}

#[test]
fn navigation_view_item_background_follows_the_theme_and_updates() {
    let background = |key| Property {
        id: PropertyId::Background,
        value: PropertyValue::Brush(Brush::Theme(ThemeBrush::Resource(key))),
    };
    let mut runtime = Runtime::new(RecordingAdapter::default());
    runtime
        .update(
            NavigationViewItem::new()
                .content(TextBlock::new().text("Inbox"))
                .background(ThemeBrush::Resource("NavigationViewItemBackgroundSelected")),
        )
        .unwrap();
    let item = runtime.graph().root().unwrap();
    assert!(
        runtime
            .graph()
            .properties(item)
            .unwrap()
            .contains(&background("NavigationViewItemBackgroundSelected"))
    );

    let mutations = runtime
        .update(
            NavigationViewItem::new()
                .content(TextBlock::new().text("Inbox"))
                .background(ThemeBrush::Resource("SubtleFillColorSecondaryBrush")),
        )
        .unwrap();
    assert!(mutations.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == item
                && clear.is_empty()
                && set.as_ref() == [background("SubtleFillColorSecondaryBrush")]
    )));

    let mutations = runtime
        .update(NavigationViewItem::new().content(TextBlock::new().text("Inbox")))
        .unwrap();
    assert!(mutations.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == item && set.is_empty() && clear.as_ref() == [PropertyId::Background]
    )));
}

#[test]
fn menu_item_icon_applies_to_items_and_submenus() {
    let icon = Icon::font("\u{E8B7}").foreground(ThemeBrush::Resource("FolderBrush"));
    assert!(matches!(
        MenuItem::item("a", "A").icon(icon.clone()),
        MenuItem::Item { icon: Some(value), .. } if value == icon
    ));
    assert!(matches!(
        MenuItem::submenu("m", "M", [MenuItem::item("a", "A")]).icon(Symbol::Folder),
        MenuItem::Submenu { icon: Some(value), .. } if value == Icon::symbol(Symbol::Folder)
    ));
    assert!(matches!(
        MenuItem::item("a", "A"),
        MenuItem::Item { icon: None, .. }
    ));
    assert_eq!(
        MenuItem::separator("s").icon(icon.clone()),
        MenuItem::separator("s")
    );
    assert_ne!(
        MenuItem::item("a", "A").icon(icon),
        MenuItem::item("a", "A").icon(Icon::font("\u{E8B7}").foreground(ThemeBrush::Accent))
    );
}

#[test]
fn menu_item_submenu_records_enabled_state() {
    assert!(matches!(
        MenuItem::submenu("m", "M", [MenuItem::item("a", "A")]),
        MenuItem::Submenu { enabled: true, .. }
    ));
    assert!(matches!(
        MenuItem::disabled_submenu("m", "M", [MenuItem::item("a", "A")]),
        MenuItem::Submenu { enabled: false, .. }
    ));
}

#[test]
fn text_box_sets_and_clears_font_size_font_weight_and_padding() {
    let mut runtime = Runtime::new(RecordingAdapter::default());
    let padding = Thickness::new(10.0, 6.0, 10.0, 6.0);
    let initial = runtime
        .update(
            TextBox::new()
                .font_size(16.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .padding(padding),
        )
        .unwrap();
    let text_box = runtime.graph().root().unwrap();
    let expected = [
        Property {
            id: PropertyId::FontSize,
            value: PropertyValue::F64(16.0),
        },
        Property {
            id: PropertyId::FontWeight,
            value: PropertyValue::FontWeight(FontWeight::SEMI_BOLD),
        },
        Property {
            id: PropertyId::Padding,
            value: PropertyValue::Thickness(padding),
        },
    ];
    let properties = runtime.graph().properties(text_box).unwrap();
    for property in &expected {
        assert!(properties.contains(property));
    }
    assert!(initial.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == text_box
                && clear.is_empty()
                && expected.iter().all(|property| set.contains(property))
    )));

    let cleared = runtime.update(TextBox::new()).unwrap();
    assert!(cleared.iter().any(|mutation| matches!(
        mutation,
        Mutation::SetProperties { object, set, clear }
            if *object == text_box
                && set.is_empty()
                && clear.as_ref() == [
                    PropertyId::FontSize,
                    PropertyId::FontWeight,
                    PropertyId::Padding,
                ]
    )));
}

#[test]
#[should_panic(expected = "TextBox.FontSize requires finite_positive")]
fn text_box_rejects_zero_font_size() {
    let _ = TextBox::new().font_size(0.0);
}

#[test]
#[should_panic(expected = "TextBox.FontSize requires finite_positive")]
fn text_box_rejects_nan_font_size() {
    let _ = TextBox::new().font_size(f64::NAN);
}

#[test]
#[should_panic(expected = "TextBox.Padding requires finite_non_negative")]
fn text_box_rejects_negative_padding() {
    let _ = TextBox::new().padding(Thickness::new(-1.0, 0.0, 0.0, 0.0));
}

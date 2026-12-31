-- @feature hooks
-- @spec docs/features/hooks.md
-- @feature observability-ui
-- @spec docs/features/observability-ui.md
-- @feature delivery-coordination
-- @spec docs/features/delivery-coordination.md
-- @boundary hook-evidence: render the read-only subscription and original firing receipts.
module HookRuns exposing (Scope, fields, filter, filterView, scope, view)

import Dict exposing (Dict)
import Html exposing (Html, a, button, code, dd, details, div, dl, dt, form, h2, h3, input, label, li, ol, option, p, pre, section, select, small, span, summary, text, ul)
import Html.Attributes exposing (class, href, maxlength, name, selected, type_, value)
import Html.Events exposing (onClick, preventDefaultOn)
import Json.Decode as D
import Json.Encode as E
import Wire exposing (Document)


type alias Scope =
    { hook : String, source : String, actionState : String, runner : String, from : String, until : String }


scope : Dict String String -> Scope
scope params =
    let
        get key = Dict.get key params |> Maybe.withDefault ""
    in
    Scope (get "hook") (get "source") (get "action_state") (get "runner_id") (get "from") (get "until")


fields : Scope -> List ( String, String )
fields active =
    [ ( "hook", active.hook ), ( "source", active.source ), ( "action_state", active.actionState ), ( "runner_id", active.runner ), ( "from", active.from ), ( "until", active.until ) ]
        |> List.filter (Tuple.second >> (/=) "")


filter : Scope -> E.Value
filter active =
    E.object
        (List.map
            (\( key, val ) -> ( key, E.string (if List.member key [ "from", "until" ] then val ++ "T00:00:00Z" else val) ))
            (fields active)
        )


filterView : (Scope -> msg) -> Scope -> Html msg
filterView apply active =
    let
        textFilter title key tag initial =
            label [ class "scope-control" ]
                [ span [ class "muted" ] [ text title ], input [ name key, type_ tag, maxlength 128, value initial ] [] ]

        control key = D.at [ "target", "elements", key, "value" ] D.string |> D.map String.trim

        states = [ "waiting", "queued", "leased", "running", "succeeded", "failed", "cancelled", "interrupted", "expired" ]
    in
    form
        [ class "toolbar hook-filters"
        , preventDefaultOn "submit"
            (D.map6 Scope (control "hook") (control "source") (control "action_state") (control "runner_id") (control "from") (control "until")
                |> D.map (\filters -> ( apply filters, True ))
            )
        ]
        [ textFilter "Hook ID" "hook" "text" active.hook
        , textFilter "Source" "source" "text" active.source
        , label [ class "scope-control" ]
            [ span [ class "muted" ] [ text "Action state" ]
            , select [ name "action_state" ]
                (option [ value "", selected (active.actionState == "") ] [ text "Any state" ]
                    :: List.map (\state -> option [ value state, selected (active.actionState == state) ] [ text (stateLabel state) ]) states
                )
            ]
        , textFilter "Runner ID" "runner_id" "text" active.runner
        , textFilter "From (UTC)" "from" "date" active.from
        , textFilter "Before (UTC)" "until" "date" active.until
        , button [ type_ "submit" ] [ text "Apply filters" ]
        ]


type alias Links msg =
    { run : String -> String
    , runs : String
    , hook : String -> String
    , subject : String -> String -> Maybe String
    , work : D.Value -> Maybe String
    , delivery : String -> String -> String
    , logs : Maybe (String -> msg)
    }


view : (String -> Html msg) -> Links msg -> String -> Document -> Html msg
view timestamp links kind document =
    case kind of
        "hook_subscriptions" ->
            definitionsView timestamp links.hook document

        "execution_run" ->
            runView timestamp links (Wire.field "run" document.root)

        "execution_logs" ->
            logView timestamp (Wire.list "entries" document.root)

        _ ->
            section [ class "panel" ]
                [ div [ class "panel-heading" ] [ h2 [] [ text "Hook runs" ] ]
                , if List.isEmpty document.rows then
                    p [ class "panel-empty" ] [ text "No hook runs match this project and filter." ]

                  else
                    ul [ class "hook-run-list" ]
                        (List.map
                            (\run ->
                                li []
                                    [ a [ href (links.run run.id) ]
                                        [ span [] [ text run.title, small [ class "muted" ] [ text (Wire.str "source" run.body) ] ]
                                        , timestamp (Wire.str "created_at" run.body)
                                        ]
                                    ]
                            )
                            document.rows
                        )
                ]


definitionsView : (String -> Html msg) -> (String -> String) -> Document -> Html msg
definitionsView timestamp hook document =
    let
        group heading empty entry items =
            section [ class "panel" ]
                [ div [ class "panel-heading" ] [ h2 [] [ text heading ] ]
                , if List.isEmpty items then
                    p [ class "panel-empty" ] [ text empty ]
                  else
                    ul [ class "hook-definition-list" ] (List.map entry items)
                ]

        subscription body =
            let
                trigger =
                    case Wire.str "event" body of
                        "" ->
                            fact "Trigger" "Papercut upvote crossing" ++ fact "Threshold" (integer "threshold" body)

                        source ->
                            fact "Event" source
                                ++ conditionFacts (Wire.field "condition" body)
                                ++ fact "Firing" (humanize (Wire.str "firing" body))
            in
            definition hook body
                (trigger
                    ++ fact "Cooldown (seconds)" (integer "cooldown_seconds" body)
                    ++ stamp timestamp "Retry scheduled" "retry_after" body
                )

        webhook body =
            definition hook body
                (fact "Source" (Wire.str "source" body)
                    ++ fact "Endpoint path" (Wire.str "endpoint_path" body)
                    ++ fact "Signature" (signatureLabel (Wire.str "authentication" body))
                )
    in
    div [ class "hook-definitions" ]
        [ group "Internal subscriptions" "No internal subscriptions are installed for this project." subscription (List.map .body document.rows)
        , group "Signed webhook routes" "The serving node has no signed webhook routes for this project." webhook (Wire.list "webhooks" document.root)
        ]


signatureLabel : String -> String
signatureLabel authentication =
    case authentication of
        "github_hmac_sha256" ->
            "GitHub HMAC-SHA256"

        "http_message_signatures_ed25519" ->
            "HTTP Message Signatures Ed25519"

        _ ->
            authentication


definition : (String -> String) -> D.Value -> List (Html msg) -> Html msg
definition hook body facts =
    let
        identity = Wire.str "id" body
        status = if D.decodeValue (D.field "enabled" D.bool) body == Ok True then "Enabled" else "Disabled"
        actions = Wire.list "actions" body |> List.map (\action -> Wire.str "capability" action ++ " · " ++ Wire.str "project" action) |> String.join ", "
        runner = Wire.field "runner" body
    in
    li []
        [ h3 [] [ a [ href (hook identity), class "trace-link" ] [ text identity ] ]
        , dl [ class "evidence-facts" ]
            (fact "Status" status ++ facts ++ fact "Revision" (Wire.str "revision" body) ++ fact "Capability · project" actions
                ++ fact "Runner group" (Wire.str "name" runner) ++ fact "Runner machine" (Wire.str "id" runner)
            )
        ]


integer : String -> D.Value -> String
integer key body =
    D.decodeValue (D.field key D.int) body |> Result.map String.fromInt |> Result.withDefault ""


duration : String -> D.Value -> String
duration key body =
    let
        unit seconds size label =
            let
                amount = seconds // size
            in
            String.fromInt amount ++ " " ++ label ++ (if amount == 1 then "" else "s")
    in
    case D.decodeValue (D.field key D.int) body of
        Err _ ->
            ""

        Ok seconds ->
            [ ( 86400, "day" ), ( 3600, "hour" ), ( 60, "minute" ) ]
                |> List.filter (\( size, _ ) -> seconds >= size && modBy size seconds == 0)
                |> List.head
                |> Maybe.map (\( size, label ) -> unit seconds size label)
                |> Maybe.withDefault (unit seconds 1 "second")


conditionFacts : D.Value -> List (Html msg)
conditionFacts condition =
    let
        label =
            case Wire.str "type" condition of
                "elapsed" ->
                    "After " ++ duration "seconds" condition

                "threshold_crossing" ->
                    let
                        metric =
                            case Wire.str "field" condition of
                                "/report_count" -> "Report count"
                                "/upvote_count" -> "Upvote count"
                                _ -> "Count"
                    in
                    String.join " " [ metric, Wire.str "operator" condition, integer "value" condition ]

                "event" ->
                    "On event"

                _ ->
                    ""
    in
    fact "Condition" label ++ fact "State filter" (Wire.str "state" condition)


runView : (String -> Html msg) -> Links msg -> D.Value -> Html msg
runView timestamp links run =
    let
        heading =
            Wire.str "hook_id" run

        event =
            Wire.field "event" run

        replay =
            case Wire.str "replay_of" event of
                "" -> []
                original -> [ dt [] [ text "Replayed from" ], dd [] [ a [ href (links.run original) ] [ text original ] ] ]
    in
    section [ class "panel hook-run" ]
        [ div [ class "panel-heading" ] [ h2 [] [ text (if heading == "" then "Run unavailable" else heading) ], a [ href links.runs ] [ text "All hook runs" ] ]
        , if heading == "" then
            p [ class "panel-empty" ] [ text "This project has no retained receipt for that run." ]

          else
            div [ class "hook-run-body" ]
                [ dl [ class "evidence-facts" ]
                    (fact "Run ID" (Wire.str "id" run)
                        ++ fact "Revision" (Wire.str "hook_revision" run)
                        ++ fact "Source" (Wire.str "source" run)
                        ++ fact "Submission digest" (Wire.str "submission_digest" run)
                        ++ fact "Event fingerprint" (Wire.str "fingerprint" event)
                        ++ replay
                        ++ stamp timestamp "Received" "created_at" run
                        ++ stamp timestamp "Deadline" "deadline" run
                        ++ stamp timestamp "Cancel requested" "cancellation_requested_at" run
                    )
                , firingView timestamp links.subject run
                , h3 [] [ text "Actions" ]
                , ol [ class "hook-actions" ] (List.map (actionView timestamp links.logs) (Wire.list "actions" run))
                , timelineView timestamp run
                , workEvidenceView links.work (Wire.field "work_evidence" run)
                , deliveryView timestamp links.delivery (Wire.list "delivery_evidence" run)
                ]
        ]


workEvidenceView : (D.Value -> Maybe String) -> D.Value -> Html msg
workEvidenceView location evidence =
    let
        subjects = Wire.list "subjects" evidence
        link subject =
            let identity = Wire.str "id" subject in
            location subject |> Maybe.map (\path -> li [] [ a [ class "trace-link", href path ] [ text (humanize (Wire.str "scope" subject) ++ " " ++ identity) ] ])
    in
    if List.isEmpty subjects then
        text ""
    else
        section []
            [ h3 [] [ text "Linked work history" ]
            , ul [] (List.filterMap link subjects)
            , if D.decodeValue (D.field "truncated" D.bool) evidence == Ok True then p [ class "muted" ] [ text "More links are recorded in work history." ] else text ""
            ]


timelineView : (String -> Html msg) -> D.Value -> Html msg
timelineView timestamp run =
    let
        actions =
            Wire.list "actions" run |> List.map (\action -> ( Wire.str "id" action, Wire.str "capability" action )) |> Dict.fromList

        point entry =
            let
                capability = Dict.get (Wire.str "job_id" entry) actions |> Maybe.withDefault ""
                state = stateLabel (Wire.str "kind" entry)
            in
            li []
                [ span [] [ text (if capability == "" then state else capability ++ " · " ++ state) ]
                , timestamp (Wire.str "occurred_at" entry)
                ]
    in
    case Wire.list "transitions" run of
        [] ->
            text ""

        entries ->
            details [ class "hook-timeline" ]
                [ summary [] [ text "Recorded transitions" ]
                , ol [] (List.map point entries)
                ]


deliveryView : (String -> Html msg) -> (String -> String -> String) -> List D.Value -> Html msg
deliveryView timestamp link entries =
    case entries of
        [] ->
            text ""

        _ ->
            section [ class "hook-delivery" ]
                [ h3 [] [ text "Delivery evidence" ]
                , ul [ class "hook-run-list" ] (List.map (deliveryEntry timestamp link) entries)
                ]


deliveryEntry : (String -> Html msg) -> (String -> String -> String) -> D.Value -> Html msg
deliveryEntry timestamp link evidence =
    let
        subject =
            Wire.field "subject" evidence

        kind =
            Wire.str "kind" subject

        identity =
            Wire.str "id" subject

        state =
            case Wire.str "current_state" evidence of
                "" ->
                    "Record unavailable"

                value ->
                    humanize value
    in
    li []
        [ a [ href (link kind identity) ]
            [ span [] [ text (humanize kind ++ " " ++ identity), small [ class "muted" ] [ text state ] ]
            , timestamp (Wire.str "linked_at" evidence)
            ]
        ]


firingView : (String -> Html msg) -> (String -> String -> Maybe String) -> D.Value -> Html msg
firingView timestamp location run =
    let
        source = Wire.str "source" run
        papercut = Wire.field "papercut_firing" run
        legacy = Wire.str "subject_id" papercut /= ""
        firing = if legacy then papercut else Wire.field "domain_firing" run
        subject = Wire.str "subject_id" firing
        record = Wire.str "record_id" firing
        subjectView =
            case location source subject of
                Just path -> a [ class "trace-link", href path ] [ text subject ]
                Nothing -> text subject

        evidence =
            if legacy then
                fact "Threshold" (integer "threshold" firing)
                    ++ fact "Previous count" (integer "previous_count" firing)
                    ++ fact "Current count" (integer "current_count" firing)

            else
                let
                    condition = Wire.field "condition" firing
                    state = Wire.str "state" firing
                in
                conditionFacts condition
                    ++ fact "State" (if state == Wire.str "state" condition then "" else state)
                    ++ fact "Record ID" (if record == subject then "" else record)
                    ++ fact "Previous count" (integer "previous_count" firing)
                    ++ fact "Report count" (integer "report_count" firing)
                    ++ fact "Current count" (integer "count" firing)
                    ++ fact "Elapsed" (duration "elapsed_seconds" firing)
    in
    if subject == "" then
        text ""

    else
        section []
            [ h3 [] [ text (if legacy then "Original papercut firing" else "Original internal firing") ]
            , dl [ class "evidence-facts" ]
                ([ dt [] [ text (if legacy then "Papercut" else "Subject") ], dd [] [ subjectView ] ]
                    ++ evidence
                    ++ fact "Transition ID" (Wire.str "transition_id" firing)
                    ++ stamp timestamp (if legacy then "Committed" else "Occurred") "occurred_at" firing
                    ++ fact "Condition revision" (Wire.str "revision" firing)
                )
            ]


actionView : (String -> Html msg) -> Maybe (String -> msg) -> D.Value -> Html msg
actionView timestamp logs action =
    let
        state =
            Wire.str "state" action

        attempt =
            Wire.field "attempt" action
    in
    li []
        [ div [ class "hook-action-heading" ]
            [ h3 [] [ text (Wire.str "capability" action) ]
            , small [ class "muted" ] [ text (stateLabel state) ]
            ]
        , dl [ class "evidence-facts" ]
            (fact "Project alias" (Wire.str "project" action)
                ++ fact "Policy revision" (Wire.str "policy_revision" action)
                ++ fact "Input failure" (humanize (Wire.str "binding_failure" action))
                ++ fact "Attempt ID" (Wire.str "id" attempt)
                ++ fact "Runner" (Wire.str "runner" attempt)
                ++ stamp timestamp "Leased" "leased_at" attempt
                ++ stamp timestamp "Lease deadline" "expires_at" attempt
                ++ stamp timestamp "Started" "started_at" attempt
                ++ stamp timestamp "Finished" "finished_at" attempt
                ++ fact "Attempt result" (humanize (Wire.str "result" attempt))
            )
        , evidenceView (Wire.field "evidence" attempt)
        , case ( logs, Wire.str "id" attempt ) of
            ( Just open, identity ) ->
                if identity == "" then text "" else button [ onClick (open identity) ] [ text "View retained logs" ]

            _ ->
                text ""
        ]


evidenceView : D.Value -> Html msg
evidenceView evidence =
    let
        outcome =
            List.filterMap
                (\( key, caption ) ->
                    if D.decodeValue (D.field key D.bool) evidence == Ok True then Just caption else Nothing
                )
                [ ( "timed_out", "Process timed out" ), ( "output_truncated", "Output truncated" ), ( "result_invalid", "Execution result failed validation" ) ]

        output =
            D.decodeValue (D.field "output" D.value) evidence |> Result.toMaybe

        exitCode =
            D.decodeValue (D.field "exit_code" D.int) evidence |> Result.toMaybe
    in
    div [ class "hook-result" ]
        [ case exitCode of
            Nothing -> text ""
            Just status -> p [ class "muted" ] [ text ("Exit code " ++ String.fromInt status) ]
        , if List.isEmpty outcome then text "" else p [ class "muted" ] [ text (String.join " · " outcome) ]
        , case output of
            Nothing -> text ""
            Just value -> div [] [ h3 [] [ text "Structured result" ], pre [ class "document-text" ] [ text (E.encode 2 value) ] ]
        ]


logView : (String -> Html msg) -> List D.Value -> Html msg
logView timestamp entries =
    section [ class "panel hook-run" ]
        [ div [ class "panel-heading" ] [ h2 [] [ text "Retained attempt logs" ] ]
        , if List.isEmpty entries then
            p [ class "panel-empty" ] [ text "No log chunks are available on this page. Check again while the attempt is running or before the retention period expires." ]

          else
            ol [ class "hook-actions hook-logs" ] (List.map (logEntry timestamp) entries)
        ]


logEntry : (String -> Html msg) -> D.Value -> Html msg
logEntry timestamp entry =
    li []
        [ div [ class "hook-action-heading muted" ]
            [ code [] [ text (Wire.str "stream" entry ++ " · " ++ String.fromInt (round (Wire.number "sequence" entry))) ]
            , timestamp (Wire.str "recorded_at" entry)
            ]
        , pre [ class "document-text" ] [ text (Wire.str "text" entry) ]
        ]


stateLabel : String -> String
stateLabel state =
    case state of
        "leased" -> "Leased · awaiting start"
        "succeeded" -> "Process succeeded"
        _ -> humanize state


humanize : String -> String
humanize raw =
    String.toUpper (String.left 1 raw) ++ String.replace "_" " " (String.dropLeft 1 raw)


fact : String -> String -> List (Html msg)
fact title value =
    if value == "" then [] else [ dt [] [ text title ], dd [] [ text value ] ]


stamp : (String -> Html msg) -> String -> String -> D.Value -> List (Html msg)
stamp timestamp title key body =
    case Wire.str key body of
        "" -> []
        value -> [ dt [] [ text title ], dd [] [ timestamp value ] ]

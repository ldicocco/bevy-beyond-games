PROGRAM main
  (* ANCHOR: declarations *)
  VAR
    (* Inputs, from the twin's Modbus server: discrete inputs 64 to 69
       and holding register 64, the arm's feedback. *)
    part_at_pick AT %IX100.0 : BOOL;
    place_occupied AT %IX100.1 : BOOL;
    quill_up AT %IX100.2 : BOOL;
    quill_down AT %IX100.3 : BOOL;
    vacuum AT %IX100.4 : BOOL;
    reset_button AT %IX100.5 : BOOL;
    arm_at AT %IW100 : INT;
    (* Outputs, to the twin: coils 64 and 65, holding register 64. *)
    quill AT %QX100.0 : BOOL;
    vacuum_valve AT %QX100.1 : BOOL;
    arm AT %QW100 : INT;
    (* The sequence: its step, the step that timed out, the time limit
       of the current step, and what it counted. *)
    step : CellStep := WaitPart;
    next : CellStep := WaitPart;
    fault_step : CellStep := WaitPart;
    limit : TIME := T#0s;
    step_timer : TON;
    reset_pressed : R_TRIG;
    picked : DINT := 0;
    placed : DINT := 0;
  END_VAR
  VAR CONSTANT
    (* The arm's taught positions, and its feedback while it moves. *)
    HOME : INT := 0;
    PICK : INT := 1;
    PLACE : INT := 2;
  END_VAR
  (* ANCHOR_END: declarations *)

  (* ANCHOR: sequence *)
  (* Waiting for material has no time limit; everything the cell does
     itself has one, counted from the start of the step. *)
  CASE step OF
    Grip, Release:
      limit := T#500ms;
    Down, Up, PlaceDown, Leave:
      limit := T#1500ms;
    ToPlace:
      limit := T#3s;
  ELSE
    limit := T#0s;
  END_CASE;
  step_timer(IN := limit > T#0s, PT := limit);
  reset_pressed(CLK := reset_button);

  (* Each step waits for the sensor that confirms the last command,
     then gives the next one. *)
  next := step;
  CASE step OF
    WaitPart:
      arm := PICK;
      IF arm_at = PICK AND part_at_pick AND quill_up THEN
        quill := TRUE;
        next := Down;
      END_IF;
    Down:
      IF quill_down THEN
        vacuum_valve := TRUE;
        next := Grip;
      END_IF;
    Grip:
      IF vacuum THEN
        quill := FALSE;
        picked := picked + 1;
        next := Up;
      END_IF;
    Up:
      IF quill_up THEN
        next := WaitPlace;
      END_IF;
    WaitPlace:
      IF NOT place_occupied THEN
        arm := PLACE;
        next := ToPlace;
      END_IF;
    ToPlace:
      IF arm_at = PLACE THEN
        quill := TRUE;
        next := PlaceDown;
      END_IF;
    PlaceDown:
      IF quill_down THEN
        vacuum_valve := FALSE;
        next := Release;
      END_IF;
    Release:
      IF NOT vacuum THEN
        quill := FALSE;
        placed := placed + 1;
        next := Leave;
      END_IF;
    Leave:
      IF quill_up THEN
        next := WaitPart;
      END_IF;
    Fault:
      (* The operator cleared the cause and pressed reset: the quill
         comes up with whatever the cup holds. *)
      IF reset_pressed.Q THEN
        quill := FALSE;
        IF fault_step = Up OR fault_step = WaitPlace
            OR fault_step = ToPlace OR fault_step = PlaceDown THEN
          next := Up;
        ELSE
          vacuum_valve := FALSE;
          next := Leave;
        END_IF;
      END_IF;
  END_CASE;

  IF next <> step THEN
    step := next;
    step_timer(IN := FALSE);
  ELSIF step_timer.Q THEN
    fault_step := step;
    step := Fault;
    step_timer(IN := FALSE);
  END_IF;
  (* ANCHOR_END: sequence *)
END_PROGRAM

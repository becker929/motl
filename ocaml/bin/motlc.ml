(* The compiler interface, SPEC section 1:

     motlc INPUT.motl -o OUTPUT.c
     motlc build PACKAGE_DIR -o OUTPUT.c
     motlc test INPUT.motl -o OUTPUT.c
     motlc test PACKAGE_DIR -o OUTPUT.c *)

let usage () =
  prerr_endline "usage: motlc INPUT.motl -o OUTPUT.c | motlc build DIR -o OUTPUT.c | motlc test FILE_OR_DIR -o OUTPUT.c";
  exit 2

let compile ~test input =
  let is_dir = Sys.file_exists input && Sys.is_directory input in
  let p, program =
    if is_dir then
      let p, kind = Package.package input ~build:(not test) in
      (p, kind = Package.Program)
    else (Package.single input, true)
  in
  Check.check_program p ~mode:(if test then Check.Test else Check.Build) ~program;
  Emit.emit p ~tests:test

let () =
  let run ~test ~dir input output =
    if dir && not (Sys.file_exists input && Sys.is_directory input) then usage ();
    if (not dir) && not test && Sys.file_exists input && Sys.is_directory input then usage ();
    match compile ~test input with
    | c -> (
      try
        Out_channel.with_open_bin output (fun oc -> Out_channel.output_string oc c);
        exit 0
      with Sys_error _ -> usage ())
    | exception Package.Unreadable -> usage ()
    | exception Diag.Error (code, file, p, msg, help) ->
      let where = if file = "" then Printf.sprintf "%d:%d" p.line p.col else Printf.sprintf "%s:%d:%d" file p.line p.col in
      Printf.eprintf "error: %s at %s: %s\n  help: %s\n" code where msg help;
      exit 1
  in
  match Array.to_list Sys.argv with
  | [ _; "build"; input; "-o"; output ] -> run ~test:false ~dir:true input output
  | [ _; "test"; input; "-o"; output ] -> run ~test:true ~dir:false input output
  | [ _; input; "-o"; output ] when input <> "build" && input <> "test" ->
    if not (Sys.file_exists input) then usage ();
    run ~test:false ~dir:false input output
  | _ -> usage ()

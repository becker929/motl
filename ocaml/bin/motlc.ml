(* motlc INPUT.motl -o OUTPUT.c  (SPEC section 1) *)

let usage () =
  prerr_endline "usage: motlc INPUT.motl -o OUTPUT.c";
  exit 2

let read_file path =
  try In_channel.with_open_bin path In_channel.input_all
  with Sys_error msg ->
    prerr_endline ("motlc: " ^ msg);
    exit 2

let compile bytes =
  let src = Source.load bytes in
  let tokens = Lexer.tokenize src in
  let funcs = Parser.parse tokens in
  Checker.check src.end_pos funcs;
  Emit.emit funcs

let () =
  match Array.to_list Sys.argv with
  | [ _; input; "-o"; output ] -> (
    match compile (read_file input) with
    | c ->
      (try Out_channel.with_open_bin output (fun oc -> Out_channel.output_string oc c)
       with Sys_error msg ->
         prerr_endline ("motlc: " ^ msg);
         exit 2);
      exit 0
    | exception Diag.Error (code, p, msg, help) ->
      Printf.eprintf "error: %s at %d:%d: %s\n  help: %s\n" code p.line p.col msg help;
      exit 1)
  | _ -> usage ()

// A $pmux with a constant 'z among its data inputs (a `case` with a 'z branch), as a chain of
// two-way multiplexers: `tribuf` makes tri-state buffers of two-way multiplexers only. Every
// other $pmux is left as it is (_TECHMAP_FAIL_).
(* techmap_celltype = "$pmux" *)
module atf15xx_pmux_z (A, B, S, Y);
  parameter WIDTH = 1;
  parameter S_WIDTH = 1;
  parameter [WIDTH-1:0] _TECHMAP_CONSTMSK_A_ = 0;
  parameter [WIDTH-1:0] _TECHMAP_CONSTVAL_A_ = 0;
  parameter [WIDTH*S_WIDTH-1:0] _TECHMAP_CONSTMSK_B_ = 0;
  parameter [WIDTH*S_WIDTH-1:0] _TECHMAP_CONSTVAL_B_ = 0;
  input [WIDTH-1:0] A;
  input [WIDTH*S_WIDTH-1:0] B;
  input [S_WIDTH-1:0] S;
  output [WIDTH-1:0] Y;
  function integer zs;
    input [WIDTH*(S_WIDTH+1)-1:0] msk;
    input [WIDTH*(S_WIDTH+1)-1:0] val;
    integer i;
    begin
      zs = 0;
      for (i = 0; i < WIDTH*(S_WIDTH+1); i = i + 1)
        if (msk[i] === 1'b1 && val[i] === 1'bz) zs = zs + 1;
    end
  endfunction
  localparam HAS_Z = zs({_TECHMAP_CONSTMSK_B_, _TECHMAP_CONSTMSK_A_}, {_TECHMAP_CONSTVAL_B_, _TECHMAP_CONSTVAL_A_});
  generate
    if (HAS_Z == 0) begin
      wire _TECHMAP_FAIL_ = 1;
    end else begin
      genvar k;
      for (k = 0; k < S_WIDTH; k = k + 1) begin : stage
        wire [WIDTH-1:0] o;
        if (k == 0) begin
          assign o = S[0] ? B[0 +: WIDTH] : A;
        end else begin
          assign o = S[k] ? B[WIDTH*k +: WIDTH] : stage[k-1].o;
        end
      end
      assign Y = stage[S_WIDTH-1].o;
    end
  endgenerate
endmodule

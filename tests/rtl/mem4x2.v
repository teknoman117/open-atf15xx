// A small memory (4 words of 2 bits): registers and multiplexers after elaboration
module mem4x2(input clk, input we, input [1:0] wa, input [1:0] ra, input [1:0] d, output [1:0] q);
  reg [1:0] mem [0:3];
  always @(posedge clk) if (we) mem[wa] <= d;
  assign q = mem[ra];
endmodule

// Mixed design: 12-bit numerically controlled oscillator. A tuning word written in two parts, a
// phase accumulator, a duty threshold compare and two quadrature square outputs.
module nco12(input clk, input rst, input wr, input a, input [7:0] d, output reg sq, output reg pw, output i, output q);
  reg [11:0] tune, phase;
  reg [7:0] duty;
  always @(posedge clk)
    if (rst) begin tune <= 0; phase <= 0; duty <= 8'h80; sq <= 0; pw <= 0; end
    else begin
      if (wr && !a) tune[7:0] <= d;
      if (wr && a) begin tune[11:8] <= d[3:0]; duty[7:4] <= d[7:4]; end
      phase <= phase + tune;
      sq <= phase[11];
      pw <= phase[11:4] < duty;
    end
  assign i = phase[11];
  assign q = phase[11] ^ phase[10];
endmodule

module cnt24(input clk, input load, input en, input [23:0] d, output reg [23:0] q);
  always @(posedge clk)
    if (load) q <= d;
    else if (en) q <= q + 1;
endmodule

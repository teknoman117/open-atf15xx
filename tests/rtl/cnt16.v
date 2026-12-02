module cnt16(input clk, input load, input en, input [15:0] d, output reg [15:0] q);
  always @(posedge clk)
    if (load) q <= d;
    else if (en) q <= q + 1;
endmodule

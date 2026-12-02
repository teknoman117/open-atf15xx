// Mixed design: stepper position controller. A 12-bit position counter runs towards a target
// register at a rate set by an 8-bit divider; direction, step and in-position outputs.
module stepper(input clk, input rst, input wr, input a, input [7:0] d, input [7:0] rate, output reg step, output reg dir, output done);
  reg [11:0] pos, target;
  reg [7:0] div;
  wire tick = div == rate;
  assign done = pos == target;
  always @(posedge clk)
    if (rst) begin pos <= 0; target <= 0; div <= 0; step <= 0; dir <= 0; end
    else begin
      if (wr && !a) target[7:0] <= d;
      if (wr && a) target[11:8] <= d[3:0];
      div <= tick ? 8'd0 : div + 8'd1;
      step <= 0;
      if (tick && !done) begin
        step <= 1;
        dir <= pos < target;
        pos <= (pos < target) ? pos + 12'd1 : pos - 12'd1;
      end
    end
endmodule
